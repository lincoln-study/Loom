//! Port of the part of `Sources/LoomUI/Portable/ScreenResolver.swift` about changes of shared modules, which reach a
//! screen through its imports, and the checks of a changed screen. `loom_compiler::changes::modules` has the rules.
//!
//! The compiler is a trait (`Compiler`); the module catalog, the clock and the folder are fields, not globals.

use super::{
    compile_cache::{Answer, CompileCache, Failure, Inputs, Modules},
    module_catalog::{SourceCatalog, Validate},
    record::Versioning,
    signing::Signer,
    storage::Folder,
};
use crate::live::paths::{path_text, resolved_file};
use loom_compiler::{
    Trust,
    changes::modules::{self, Module, Root},
};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    rc::Rc,
    sync::Arc,
};

/// What the screen resolver needs from the Loom compiler and the libraries.
pub trait Compiler {
    type Doc: Clone;

    /// `LoomCompilation.document`: the modules are only given when the source may import some.
    fn compile(
        &self,
        source: &str,
        prelude: Option<&str>,
        trust: Trust,
        refuses_sensitive: bool,
        modules: Option<Modules>,
        source_id: Option<&str>,
    ) -> Result<Self::Doc, Failure>;

    /// `libraries.violation(document, trust:)`.
    fn violation(&self, doc: &Self::Doc, trust: Trust, refuses_sensitive: bool) -> Option<String>;

    /// The names of the state a document keeps.
    fn state_names(&self, doc: &Self::Doc) -> Vec<String>;

    /// Whether the document says `meta sensitive`.
    fn is_sensitive(&self, doc: &Self::Doc) -> bool;

    /// `LoomScreenContract(bundled).accepts(LoomScreenContract(candidate))`.
    fn accepts(&self, bundled: &Self::Doc, candidate: &Self::Doc) -> bool;

    /// The candidate with the bundled screen's `meta` and title (what a skin's page takes over).
    fn keep_identity(&self, candidate: Self::Doc, bundled: &Self::Doc) -> Self::Doc;

    /// A comparable form of the libraries in use, for the compile cache.
    fn libraries(&self, refuses_sensitive: bool) -> BTreeMap<String, String>;
}

/// `LoomScreenOrigin`, the cases the override checks produce.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Origin {
    Bundled,
    Skin,
    Override(PathBuf),
    RejectedOverride(PathBuf, String),
    UserPrelude(PathBuf),
    UserPreludeFallback(PathBuf, String),
}

impl Origin {
    pub fn user_change_url(&self) -> Option<&Path> {
        match self {
            Origin::Override(url) | Origin::UserPrelude(url) => Some(url),
            _ => None,
        }
    }

    pub fn is_user_change(&self) -> bool {
        self.user_change_url().is_some()
    }

    pub fn is_outdated(&self) -> bool {
        matches!(self, Origin::RejectedOverride(_, reason) if reason.starts_with(super::storage::OUTDATED_PREFIX))
    }
}

pub type ModuleResolver = Rc<dyn Fn(&str, Option<&str>) -> Answer>;

pub use loom_compiler::changes::rules::may_import_modules;

/// The folders that the imports of a screen are looked up in.
#[derive(Clone, Default)]
pub struct Folders {
    /// The resolved folder of the screen in the app, and who checks its files.
    pub served: Option<(String, Option<Validate>)>,
    /// The folder of changes.
    pub changes: Option<Folder>,
    /// The changed modules that are in use.
    pub active: Vec<String>,
}

impl Folders {
    pub fn beside(served: &Path, validate: Option<Validate>) -> Self {
        let served = Some((path_text(&resolved_file(served)), validate));
        Self { served, ..Self::default() }
    }

    fn import(&self, find: impl Fn(&modules::Modules) -> Result<Module, String>) -> Answer {
        let allowed = |file: &str, data: &[u8]| {
            let validate = self.served.as_ref().and_then(|(_, validate)| validate.as_ref());
            validate.map_or(Ok(()), |validate| validate(Path::new(file), data))
        };
        let accepted = |file: &str, data: &[u8]| {
            let problem = self.changes.as_ref().and_then(|folder| folder.rejection(Path::new(file), data));
            problem.map_or(Ok(()), Err)
        };
        let changes = self.changes.as_ref().and_then(|folder| folder.directory.as_deref());
        let changes = changes.map(|folder| path_text(&resolved_file(folder)));
        let found = find(&modules::Modules {
            served: self.served.as_ref().map(|(path, _)| Root { path, check: &allowed }),
            changes: changes.as_deref().map(|path| Root { path, check: &accepted }),
            active: &self.active,
        });
        found.map(Into::into)
    }

    /// The imports of a changed screen, or of any file when there are no changes.
    pub fn for_change(self, is_known: impl Fn(&str) -> bool + 'static) -> ModuleResolver {
        Rc::new(move |path, importer| {
            self.import(|modules| modules.for_change(path, importer, &is_known))
        })
    }

    /// The imports of a screen of the app; `new` is a module with the text that is being checked.
    fn for_screen(self, new: Option<(String, String)>) -> ModuleResolver {
        Rc::new(move |path, _| {
            let new = |id: &str| {
                let (_, text) = new.as_ref().filter(|(checked, _)| checked == id)?;
                Some(Ok(text.clone()))
            };
            self.import(|modules| modules.for_screen(path, &new))
        })
    }
}

/// `LoomScreenResolver`: the override folder with the compiler, the components prelude and the module catalog.
pub struct ScreenResolver<C: Compiler> {
    pub folder: Folder,
    pub compiler: C,
    pub prelude: Option<String>,
    pub override_trust: Trust,
    pub grants_app_access: bool,
    pub cache: Option<CompileCache<C::Doc>>,
    pub sources: Option<Arc<SourceCatalog>>,
    pub locked_screen: Option<Rc<dyn Fn(&str) -> bool>>,
    pub baseline_source: Option<Rc<dyn Fn(&str) -> Option<PathBuf>>>,
    pub versioning: Option<Versioning>,
    /// `baselineModules`: where the modules of the bundled screen are read from.
    pub baseline_modules: Option<Rc<dyn Fn(&str) -> Option<ModuleResolver>>>,
    /// `LoomScreenResolver.activeSkin`
    pub active_skin: Option<Rc<dyn Fn() -> Option<super::resolver::Skin<C::Doc>>>>,
    /// `preludeLookup`
    pub prelude_lookup: Option<Rc<dyn super::resolver::PreludeLookup<C>>>,
}

impl<C: Compiler> ScreenResolver<C> {
    pub fn new(
        directory: Option<PathBuf>,
        prelude: Option<&str>,
        signer: Option<Rc<Signer>>,
        require_signatures: bool,
        compiler: C,
    ) -> Self {
        let mut folder = Folder::default();
        folder.directory = directory;
        folder.signer = signer;
        folder.require_signatures = require_signatures;
        Self {
            folder,
            compiler,
            prelude: prelude.map(str::to_owned),
            override_trust: Trust::User,
            grants_app_access: false,
            cache: None,
            sources: None,
            locked_screen: None,
            baseline_source: None,
            versioning: None,
            baseline_modules: None,
            active_skin: None,
            prelude_lookup: None,
        }
    }

    pub fn directory(&self) -> Option<&Path> {
        self.folder.directory.as_deref()
    }

    pub fn document_trust(&self) -> Trust {
        if self.grants_app_access {
            Trust::App
        } else {
            self.override_trust
        }
    }

    pub fn refuses_sensitive(&self) -> bool {
        self.override_trust != Trust::App
    }

    /// Whether versions are tracked: not for an app-trusted resolver, and only with a versioning set.
    pub fn tracks_versions(&self) -> bool {
        self.override_trust != Trust::App && self.versioning.is_some()
    }

    pub fn current_base(&self, id: &str) -> Option<super::Base> {
        if self.override_trust == Trust::App {
            return None;
        }
        self.versioning
            .as_ref()
            .map(|versioning| versioning.base(id))
    }

    /// Copies the resolver's settings into the folder: versioning, and the locks (screens and modules).
    /// Call it again after changing `versioning`, `override_trust`, `sources` or `locked_screen`.
    pub fn sync_folder(&mut self) {
        self.folder.versioning = if self.override_trust == Trust::App {
            None
        } else {
            self.versioning.clone()
        };
        let trust = self.override_trust;
        let screen = self.locked_screen.clone();
        let sources = self.sources.clone();
        self.folder.locked = Some(Rc::new(move |id: &str| {
            if trust == Trust::App {
                return false;
            }
            screen.as_ref().is_some_and(|locked| locked(id))
                || sources.as_ref().is_some_and(|catalog| {
                    catalog.is_module(id) && catalog.lock_reason(id).is_some()
                })
        }));
    }

    pub fn is_locked(&self, id: &str) -> bool {
        self.folder.is_locked(id)
    }

    pub fn is_module(&self, id: &str) -> bool {
        self.sources
            .as_ref()
            .is_some_and(|catalog| catalog.is_module(id))
    }

    pub fn module_lock(&self, id: &str) -> Option<String> {
        let catalog = self
            .sources
            .as_ref()
            .filter(|catalog| catalog.is_module(id))?;
        catalog.lock_reason(id)
    }

    pub fn base_prelude(&self) -> Option<&str> {
        self.prelude.as_deref()
    }

    /// The signed `components.loom` joined to the prelude.
    pub fn user_components(&self) -> Option<String> {
        let path = self.folder.components_path()?;
        let data = self.folder.read_source(&path).ok()?;
        if self.folder.rejection(&path, &data).is_some() {
            return None;
        }
        let source = String::from_utf8(data).ok()?;
        let parts: Vec<&str> = self
            .base_prelude()
            .into_iter()
            .chain([source.as_str()])
            .collect();
        Some(parts.join("\n"))
    }

    pub fn effective_prelude(&self) -> Option<String> {
        self.user_components()
            .or_else(|| self.base_prelude().map(str::to_owned))
    }

    fn compile_document(
        &self,
        source: &str,
        prelude: Option<&str>,
        modules: Option<Modules>,
        source_id: Option<&str>,
    ) -> Result<C::Doc, Failure> {
        let modules = modules.filter(|_| may_import_modules(source));
        self.compiler.compile(
            source,
            prelude,
            self.document_trust(),
            self.refuses_sensitive(),
            modules,
            source_id,
        )
    }

    /// `LoomScreenResolver.compile`.
    pub fn compile(&self, source: &str) -> Result<C::Doc, Failure> {
        let prelude = self.effective_prelude();
        self.compile_document(source, prelude.as_deref(), None, None)
    }

    pub fn contract_violation(&self, candidate: &C::Doc, bundled: &C::Doc) -> Option<String> {
        let names = self.compiler.state_names(candidate);
        let missing: Vec<String> = self
            .compiler
            .state_names(bundled)
            .into_iter()
            .filter(|name| !names.contains(name))
            .collect();
        (!missing.is_empty()).then(|| format!("missing state: {}", missing.join(", ")))
    }

    pub fn change_refusal(&self, id: &str, bundled: Option<&C::Doc>) -> Option<String> {
        if self.is_locked(id) {
            return Some(format!("{id} is a locked screen and can't be changed"));
        }
        if self.override_trust != Trust::App
            && bundled.is_some_and(|doc| self.compiler.is_sensitive(doc))
        {
            return Some(format!("{id} is a sensitive screen and can't be changed"));
        }
        None
    }

    /// `LoomScreenResolver.validate`: why a changed source may not replace the bundled screen, or nil.
    pub fn validate(&self, id: &str, source: &str, bundled: &C::Doc) -> Option<String> {
        if let Some(problem) = self.change_refusal(id, Some(bundled)) {
            return Some(problem);
        }
        let prelude = self.effective_prelude();
        let candidate = match self.compile_override_source(id, source, prelude.as_deref(), false) {
            Ok(candidate) => candidate,
            Err(error) => return Some(error.message),
        };
        if let Some(problem) =
            self.compiler
                .violation(&candidate, self.document_trust(), self.refuses_sensitive())
        {
            return Some(problem);
        }
        self.contract_violation(&candidate, bundled)
    }

    fn source_id(&self, id: &str) -> Option<String> {
        self.directory().map(|directory| {
            path_text(&resolved_file(&directory.join(format!("{id}.loom"))))
        })
    }

    fn compile_override_source(
        &self,
        id: &str,
        source: &str,
        prelude: Option<&str>,
        cached: bool,
    ) -> Result<C::Doc, Failure> {
        let modules = may_import_modules(source)
            .then(|| self.override_module_resolver(Some(id), None))
            .flatten();
        let source_id = self.source_id(id);
        let compile = |modules: Option<Modules>| {
            self.compile_document(source, prelude, modules, source_id.as_deref())
        };
        let modules_ref = modules.as_deref().map(|resolver| resolver as Modules);
        match (&self.cache, cached) {
            (Some(cache), true) => {
                let libraries = self.compiler.libraries(self.refuses_sensitive());
                let inputs = Inputs {
                    source: source.as_bytes(),
                    prelude,
                    trust: self.document_trust(),
                    refuses_sensitive: self.refuses_sensitive(),
                    libraries: &libraries,
                    source_id: source_id.as_deref(),
                };
                cache.document(id, &inputs, modules_ref, compile)
            }
            _ => compile(modules_ref),
        }
    }

    /// `LoomScreenResolver.compileOverride`.
    pub fn compile_override(&self, id: &str, data: &[u8]) -> Result<C::Doc, Failure> {
        let source =
            super::module_catalog::source_text(data, &format!("{id}.loom")).map_err(|message| {
                Failure {
                    message,
                    transient: false,
                }
            })?;
        let prelude = self.effective_prelude();
        self.compile_override_source(id, &source, prelude.as_deref(), true)
    }

    /// The folder of a screen in the app.
    fn served(&self, id: &str, bundled: Option<&Path>) -> Option<Folders> {
        let catalog = self.sources.as_ref();
        let path = bundled
            .map(Path::to_path_buf)
            .or_else(|| catalog.and_then(|catalog| catalog.path_of(id)))
            .or_else(|| self.baseline_source.as_ref().and_then(|lookup| lookup(id)))?;
        Some(self.beside(&path))
    }

    fn beside(&self, screen: &Path) -> Folders {
        let validate = self.sources.as_ref().and_then(|catalog| catalog.validate());
        Folders::beside(screen.parent().unwrap_or(Path::new("")), validate)
    }

    fn with_changes(&self, folders: Folders, active: Vec<String>) -> Folders {
        Folders { changes: Some(self.folder.clone()), active, ..folders }
    }

    pub fn baseline_modules(&self, id: &str, bundled: Option<&Path>) -> Option<ModuleResolver> {
        Some(self.served(id, bundled)?.for_change(|_| false))
    }

    pub fn override_module_resolver(
        &self,
        id: Option<&str>,
        bundled: Option<&Path>,
    ) -> Option<ModuleResolver> {
        let served = id.and_then(|id| self.served(id, bundled));
        if served.is_none() && self.directory().is_none() {
            return None;
        }
        let catalog = self.sources.clone().filter(|_| id.is_some());
        let is_known = move |id: &str| {
            catalog.as_ref().is_some_and(|catalog| catalog.path_of(id).is_some())
        };
        let folders = self.with_changes(served.unwrap_or_default(), self.active_module_overrides());
        Some(folders.for_change(is_known))
    }

    /// The changed modules that are in use.
    pub fn active_module_overrides(&self) -> Vec<String> {
        let (Some(folder), Some(catalog)) = (self.directory(), self.sources.as_ref()) else {
            return Vec::new();
        };
        let mut ids = catalog.changed_modules(folder);
        ids.retain(|id| self.active_override_source(id).is_some());
        ids
    }

    /// `checked`: the candidate when it passes the library and contract checks, else the bundled screen.
    pub fn checked(
        &self,
        path: &Path,
        bundled: &C::Doc,
        compile: impl FnOnce() -> Result<C::Doc, String>,
    ) -> (C::Doc, Origin) {
        match compile() {
            Ok(candidate) => {
                let problem = self
                    .compiler
                    .violation(&candidate, self.document_trust(), self.refuses_sensitive())
                    .or_else(|| self.contract_violation(&candidate, bundled));
                match problem {
                    Some(problem) => (
                        bundled.clone(),
                        Origin::RejectedOverride(path.to_path_buf(), problem),
                    ),
                    None => (candidate, Origin::Override(path.to_path_buf())),
                }
            }
            Err(error) => (
                bundled.clone(),
                Origin::RejectedOverride(path.to_path_buf(), error),
            ),
        }
    }

    /// `LoomScreenResolver.resolve` without skins and the prelude lookup: the override when it passes, else the
    /// bundled screen and why.
    pub fn resolve(&self, id: &str, bundled: &C::Doc) -> (C::Doc, Origin) {
        self.resolve_page(id, bundled, false)
    }

    /// `resolvePage`: the bundled screen, a skin's, the user's components', or the override of the screen.
    pub fn resolve_page(&self, id: &str, bundled: &C::Doc, opening: bool) -> (C::Doc, Origin) {
        if self.override_trust != Trust::App && self.compiler.is_sensitive(bundled) {
            if let Some(lookup) = &self.prelude_lookup {
                lookup.refuse(id);
            }
            return (bundled.clone(), Origin::Bundled);
        }
        let Some(path) = self.folder.override_path(id) else {
            if let Some(changed) = self.module_overridden(id, bundled) {
                return changed;
            }
            if let Some(skin) = self.active_skin.as_ref().and_then(|skin| skin()) {
                if self.skin_refusal(id, Some(bundled), &skin).is_some() {
                    return (bundled.clone(), Origin::Bundled);
                }
                if !self.takes_only_protected_components(&skin, id)
                    && let Some(candidate) = (skin.replacement)(id)
                {
                    if !self.compiler.accepts(bundled, &candidate) {
                        return (bundled.clone(), Origin::Bundled);
                    }
                    return (self.compiler.keep_identity(candidate, bundled), Origin::Skin);
                }
            }
            return self
                .prelude_lookup
                .as_ref()
                .and_then(|lookup| lookup.lookup(id, bundled, self, opening))
                .unwrap_or_else(|| (bundled.clone(), Origin::Bundled));
        };
        if path
            .extension()
            .and_then(|e| e.to_str())
            .map(str::to_lowercase)
            .as_deref()
            != Some("loom")
        {
            return (
                bundled.clone(),
                Origin::RejectedOverride(path, "only .loom source files are accepted".into()),
            );
        }
        self.checked(&path, bundled, || {
            let data = self.folder.read_source(&path).map_err(|e| e.to_string())?;
            if let Some(problem) = self
                .folder
                .rejection(&path, &data)
                .or_else(|| self.folder.version_problem(id, &data))
            {
                return Err(problem);
            }
            self.compile_override(id, &data)
                .map_err(|failure| failure.message)
        })
    }

    pub fn module_overridden(&self, id: &str, bundled: &C::Doc) -> Option<(C::Doc, Origin)> {
        let catalog = self
            .sources
            .as_ref()
            .filter(|catalog| catalog.has_modules())?;
        if self.is_locked(id) {
            return None;
        }
        let active = self.active_module_overrides();
        if active.is_empty() {
            return None;
        }
        let used = catalog.closure(id).into_iter().find(|module| active.contains(module))?;
        let path = self.directory()?.join(format!("{used}.loom"));
        let Some(served) = catalog.source_of(id) else {
            return Some((
                bundled.clone(),
                Origin::RejectedOverride(path, format!("the source of {id} is not available yet")),
            ));
        };
        let prelude = self.effective_prelude();
        let source_id = path_text(&served.path);
        let modules = self.with_changes(self.beside(&served.path), active).for_screen(None);
        let modules_ref = Some(modules.as_ref() as Modules);
        let compile = |modules: Option<Modules>| {
            self.compile_document(&served.text, prelude.as_deref(), modules, Some(&source_id))
        };
        Some(self.checked(&path, bundled, || {
            match &self.cache {
                Some(cache) => {
                    let libraries = self.compiler.libraries(self.refuses_sensitive());
                    let inputs = Inputs {
                        source: served.text.as_bytes(),
                        prelude: prelude.as_deref(),
                        trust: self.document_trust(),
                        refuses_sensitive: self.refuses_sensitive(),
                        libraries: &libraries,
                        source_id: Some(&source_id),
                    };
                    cache.document(&format!("modules:{id}"), &inputs, modules_ref, compile)
                }
                None => compile(modules_ref),
            }
            .map_err(|failure| failure.message)
        }))
    }

    /// The screens that import a module, compiled with the module's new source in place of the file.
    pub fn compile_importers(
        &self,
        module: &str,
        source: &str,
        limit: usize,
    ) -> Vec<(String, Result<C::Doc, String>)> {
        let Some(catalog) = self.sources.as_ref() else {
            return Vec::new();
        };
        let active = self.active_module_overrides();
        let mut out = Vec::new();
        for screen in catalog.importers_of(module).into_iter().take(limit) {
            let Some(served) = catalog.source_of(&screen) else {
                continue;
            };
            let own = self.active_override_source(&screen);
            let modules = self
                .with_changes(self.beside(&served.path), active.clone())
                .for_screen(Some((module.to_owned(), source.to_owned())));
            let source_id = match &own {
                None => Some(path_text(&served.path)),
                Some(_) => self.source_id(&screen),
            };
            let prelude = self.effective_prelude();
            let modules_ref = Some(modules.as_ref() as Modules);
            let text = own.as_deref().unwrap_or(&served.text);
            let result = self
                .compile_document(text, prelude.as_deref(), modules_ref, source_id.as_deref())
                .map_err(|failure| failure.message);
            out.push((screen, result));
        }
        out
    }

    pub fn active_override_source(&self, id: &str) -> Option<String> {
        self.folder.active_override_source(id)
    }

    pub fn validate_module(&self, id: &str, source: &str) -> Option<String> {
        if let Some(problem) = self.module_lock(id) {
            return Some(problem);
        }
        let compiled = self.compile_importers(id, source, 8);
        if compiled.is_empty() {
            return Some(format!("no screen imports {id}"));
        }
        for (screen, result) in compiled {
            match result {
                Ok(document) => {
                    if let Some(problem) = self.compiler.violation(
                        &document,
                        self.document_trust(),
                        self.refuses_sensitive(),
                    ) {
                        return Some(format!("{screen}: {problem}"));
                    }
                }
                Err(error) => return Some(format!("{screen} does not compile with it: {error}")),
            }
        }
        None
    }

    pub fn module_dependents(
        &self,
        ids: &std::collections::BTreeSet<String>,
        screens: &std::collections::BTreeSet<String>,
    ) -> std::collections::BTreeSet<String> {
        SourceCatalog::module_dependents(ids, screens, self.sources.as_deref())
    }
}
