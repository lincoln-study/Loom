//! Which file the `import` of a screen stands for, and whether it may be used. A screen of the app reads the files
//! beside it and the changes that are in use. A changed screen reads the folder of changes first.

use super::{
    module_catalog::SOURCE_BYTES,
    paths::{path_text, resolved_file},
};
use crate::{
    ModuleSource,
    command::driver::{decoded_text, missing_module, open},
};
use loom_wire_bytes::encode_base64;
use std::{
    fs,
    io::{ErrorKind, Read},
    path::{Path, PathBuf},
};

/// Why these very bytes of a file may not be used.
pub type Check<'a> = &'a dyn Fn(&str, &[u8]) -> Result<(), String>;

/// A folder of modules. Its path is resolved and written as the host does; every id in it starts with this text.
pub struct Root<'a> {
    pub path: &'a str,
    pub check: Check<'a>,
}

pub enum Content {
    Text(String),
    Picture(Vec<u8>),
}

pub struct Module {
    pub id: String,
    pub content: Content,
}

impl From<Module> for ModuleSource {
    fn from(module: Module) -> Self {
        let text = match module.content {
            Content::Text(text) => text,
            Content::Picture(data) => encode_base64(&data),
        };
        Self { id: module.id, text }
    }
}

struct File {
    id: String,
    /// The path below the folder.
    name: String,
    path: PathBuf,
}

/// The bytes of a regular file of at most 1 MiB, or `None` when there is no file.
pub(super) fn bytes_of(file: &Path) -> Result<Option<Vec<u8>>, String> {
    let info = match fs::metadata(file) {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        info => info.map_err(|error| error.to_string())?,
    };
    if !info.is_file() || info.len() > SOURCE_BYTES {
        return Err("module must be a regular file of at most 1 MiB".into());
    }
    let mut data = Vec::with_capacity(info.len() as usize);
    let opened = open(file).and_then(|file| file.take(SOURCE_BYTES + 1).read_to_end(&mut data));
    opened.map_err(|error| error.to_string())?;
    if data.len() as u64 > SOURCE_BYTES {
        return Err("module must be at most 1 MiB".into());
    }
    Ok(Some(data))
}

/// The screen or module that a file directly in a folder belongs to.
fn id_of(name: &str) -> Option<&str> {
    name.strip_suffix(".loom").filter(|id| !id.contains('/'))
}

impl Root<'_> {
    fn id(&self, name: &str) -> String {
        format!("{}/{name}", self.path.trim_end_matches('/'))
    }

    fn find(&self, path: &str, importer: Option<&str>) -> Result<File, String> {
        let root = resolved_file(Path::new(self.path));
        let folder = match importer.map(Path::new) {
            None => root.clone(),
            Some(importer) => {
                let file = resolved_file(importer);
                let folder = file.parent().filter(|folder| importer.is_absolute() && folder.starts_with(&root));
                folder.ok_or("module importer leaves the source directory")?.to_owned()
            }
        };
        let path = resolved_file(&folder.join(path.trim_start_matches('/')));
        let name = path.strip_prefix(&root).map(path_text).ok().filter(|name| !name.is_empty());
        let name = name.ok_or("module path leaves the source directory")?;
        Ok(File { id: self.id(&name), name, path })
    }

    fn content(&self, file: &File) -> Result<Option<Content>, String> {
        let Some(data) = bytes_of(&file.path)? else { return Ok(None) };
        let extension = file.path.extension().map(|name| name.to_string_lossy().to_lowercase());
        if matches!(extension.as_deref(), Some("ase" | "aseprite")) {
            (self.check)(&file.id, &data)?;
            return Ok(Some(Content::Picture(data)));
        }
        let text = String::from_utf8(data).map_err(|_| "module must be UTF-8 and at most 1 MiB")?;
        (self.check)(&file.id, text.as_bytes())?;
        Ok(Some(Content::Text(decoded_text(text))))
    }

    fn module(&self, path: &str, importer: Option<&str>) -> Result<Module, String> {
        let file = self.find(path, importer)?;
        let content = self.content(&file)?.ok_or_else(|| missing_module(&file.path))?;
        Ok(Module { id: file.id, content })
    }
}

/// Where the imports of one screen are looked up.
pub struct Modules<'a> {
    /// The folder of the screen in the app.
    pub served: Option<Root<'a>>,
    /// The folder of changes.
    pub changes: Option<Root<'a>>,
    /// The changed modules that are in use.
    pub active: &'a [String],
}

impl Modules<'_> {
    fn is_active(&self, id: &str) -> bool {
        self.active.iter().any(|active| active == id)
    }

    /// An import of a screen of the app. `new` is the text of a module that is being checked.
    pub fn for_screen(
        &self,
        path: &str,
        new: &dyn Fn(&str) -> Option<Result<String, String>>,
    ) -> Result<Module, String> {
        let served = self.served.as_ref().ok_or("no module folder")?;
        let name = path.strip_prefix("./").unwrap_or(path);
        let id = id_of(name);
        if let Some(text) = id.and_then(new) {
            return Ok(Module { id: served.id(name), content: Content::Text(text?) });
        }
        let changes = self.changes.as_ref().filter(|_| id.is_some_and(|id| self.is_active(id)));
        changes.unwrap_or(served).module(name, None)
    }

    /// An import of a changed screen. A module that the app knows comes from the app while its change isn't in use, and
    /// so does a module without a file among the changes.
    pub fn for_change(
        &self,
        path: &str,
        importer: Option<&str>,
        is_known: &dyn Fn(&str) -> bool,
    ) -> Result<Module, String> {
        let Some(changes) = &self.changes else {
            return self.served.as_ref().ok_or("no module folder")?.module(path, importer);
        };
        let file = changes.find(path, importer)?;
        let own = changes.content(&file)?;
        let is_unused = || id_of(&file.name).is_some_and(|id| !self.is_active(id) && is_known(id));
        let is_module = file.path.extension().is_some_and(|name| name.eq_ignore_ascii_case("loom"));
        let content = match (own, &self.served) {
            (Some(own), _) if !is_unused() => own,
            (own, Some(served)) if own.is_some() || is_module => served.module(&file.name, None)?.content,
            (Some(_), _) => return Err(format!("no baseline module for {}", file.name)),
            (None, _) => return Err(missing_module(&file.path)),
        };
        Ok(Module { id: file.id, content })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};

    /// A folder of the app and a folder of changes, removed at the end.
    struct Files(PathBuf);

    impl Files {
        fn new(name: &str, files: &[(&str, &str)]) -> Self {
            let folder = std::env::temp_dir().join(format!("loom-modules-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&folder);
            fs::create_dir_all(folder.join("app/parts")).unwrap();
            fs::create_dir_all(folder.join("changes/parts")).unwrap();
            let folder = Self(resolved_file(&folder));
            files.iter().for_each(|(name, text)| folder.put(name, text.as_bytes()));
            folder
        }

        fn put(&self, name: &str, data: &[u8]) {
            fs::write(self.0.join(name), data).unwrap();
        }

        fn path(&self, name: &str) -> String {
            path_text(&self.0.join(name))
        }
    }

    impl Drop for Files {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    type Found = Result<(String, String), String>;

    fn text(found: Result<Module, String>) -> Found {
        found.map(ModuleSource::from).map(|module| (module.id, module.text))
    }

    fn any(_: &str, _: &[u8]) -> Result<(), String> {
        Ok(())
    }

    #[test]
    fn a_module_is_read_below_its_folder() {
        let files = [("app/row.loom", "row"), ("app/parts/row.loom", "part"), ("changes/row.loom", "changed")];
        let files = Files::new("below", &files);
        let served = Some(Root { path: &files.path("app"), check: &any });
        let modules = Modules { served, changes: None, active: &[] };
        let get = |path: &str, importer: Option<&str>| text(modules.for_change(path, importer, &|_| false));
        let found = |name: &str, text: &str| Ok((files.path(name), text.to_owned()));
        let (screen, part) = (files.path("app/screen.loom"), files.path("app/parts/part.loom"));
        assert_eq!(get("./row.loom", None), found("app/row.loom", "row"));
        assert_eq!(get("/row.loom", None), found("app/row.loom", "row"));
        assert_eq!(get("./row.loom", Some(&screen)), found("app/row.loom", "row"));
        assert_eq!(get("./row.loom", Some(&part)), found("app/parts/row.loom", "part"));
        assert_eq!(get("../row.loom", Some(&part)), found("app/row.loom", "row"));
        for path in ["../changes/row.loom", "parts/../../changes/row.loom", "parts/..", ".", ""] {
            assert_eq!(get(path, None), Err("module path leaves the source directory".into()), "{path}");
        }
        let beside = files.path("app") + "s/row.loom";
        let outside = ["app", "changes/row.loom", "app/../changes/row.loom"].map(|name| files.path("") + name);
        for importer in outside.iter().map(String::as_str).chain([beside.as_str(), "row.loom", "app/row.loom"]) {
            let reason = "module importer leaves the source directory";
            assert_eq!(get("./row.loom", Some(importer)), Err(reason.into()), "{importer}");
        }
        assert_eq!(get("./gone.loom", None), Err(missing_module(Path::new("gone.loom"))));
    }

    #[cfg(unix)]
    #[test]
    fn a_link_is_followed_before_its_file_is_looked_at() {
        use std::os::unix::fs::symlink;
        let files = Files::new("links", &[("app/row.loom", "row"), ("changes/row.loom", "changed")]);
        symlink(files.0.join("app"), files.0.join("same")).unwrap();
        symlink("row.loom", files.0.join("app/inside.loom")).unwrap();
        symlink("../changes/row.loom", files.0.join("app/outside.loom")).unwrap();
        let served = Some(Root { path: &files.path("same"), check: &any });
        let modules = Modules { served, changes: None, active: &[] };
        let get = |path: &str, importer: Option<&str>| text(modules.for_change(path, importer, &|_| false));
        let row = Ok((files.path("same/row.loom"), "row".to_owned()));
        for importer in [None, Some("app/screen.loom"), Some("same/screen.loom")] {
            let importer = importer.map(|name| files.path(name));
            assert_eq!(get("./row.loom", importer.as_deref()), row);
            assert_eq!(get("./inside.loom", importer.as_deref()), row);
            let reason = "module path leaves the source directory";
            assert_eq!(get("./outside.loom", importer.as_deref()), Err(reason.into()));
        }
    }

    #[test]
    fn a_file_is_checked_by_its_own_bytes_before_it_is_used() {
        let files = Files::new("bytes", &[("app/mark.loom", "\u{feff}row"), ("app/refused.loom", "row")]);
        files.put("app/full.loom", &[b'a'; SOURCE_BYTES as usize]);
        files.put("app/large.loom", &[b'a'; SOURCE_BYTES as usize + 1]);
        files.put("app/latin.loom", b"caf\xe9");
        files.put("app/art.ASE", b"\xe0\xa5");
        let asked = RefCell::new(Vec::new());
        let check = |file: &str, data: &[u8]| {
            asked.borrow_mut().push((file.to_owned(), data.to_vec()));
            if file.ends_with("refused.loom") { Err("not signed".to_owned()) } else { Ok(()) }
        };
        let served = Some(Root { path: &files.path("app"), check: &check });
        let modules = Modules { served, changes: None, active: &[] };
        let get = |path: &str| modules.for_change(path, None, &|_| false);
        let large = "module must be a regular file of at most 1 MiB";
        for (path, reason) in [
            ("./large.loom", large),
            ("./parts", large),
            ("./latin.loom", "module must be UTF-8 and at most 1 MiB"),
            ("./gone.loom", &missing_module(Path::new("gone.loom"))),
        ] {
            assert_eq!(text(get(path)), Err(reason.into()));
        }
        assert!(asked.take().is_empty());
        assert_eq!(text(get("./refused.loom")), Err("not signed".into()));
        assert_eq!(text(get("./mark.loom")), Ok((files.path("app/mark.loom"), "row".into())));
        assert!(
            matches!(get("./full.loom").unwrap().content, Content::Text(text) if text.len() as u64 == SOURCE_BYTES)
        );
        assert!(matches!(get("./art.ASE").unwrap().content, Content::Picture(data) if data == b"\xe0\xa5"));
        let bytes = [b"row".to_vec(), "\u{feff}row".into(), vec![b'a'; SOURCE_BYTES as usize], b"\xe0\xa5".to_vec()];
        let names = ["refused.loom", "mark.loom", "full.loom", "art.ASE"].map(|name| files.path("app/") + name);
        assert_eq!(asked.take(), names.into_iter().zip(bytes).collect::<Vec<_>>());
    }

    const BOTH: [(&str, &str); 7] = [
        ("app/row.loom", "row"),
        ("app/cell.loom", "cell"),
        ("app/only.loom", "only"),
        ("app/parts/row.loom", "part"),
        ("changes/row.loom", "my row"),
        ("changes/cell.loom", "my cell"),
        ("changes/parts/row.loom", "my part"),
    ];

    #[test]
    fn a_screen_of_the_app_reads_the_changes_in_use() {
        let files = Files::new("shipped", &BOTH);
        let refuses = Cell::new(false);
        let signed = |_: &str, _: &[u8]| if refuses.get() { Err("not signed".to_owned()) } else { Ok(()) };
        let modules = Modules {
            served: Some(Root { path: &files.path("app"), check: &any }),
            changes: Some(Root { path: &files.path("changes"), check: &signed }),
            active: &["other".into(), "row".into()],
        };
        let found = |name: &str, text: &str| Ok((files.path(name), text.to_owned()));
        let get = |path: &str| text(modules.for_screen(path, &|_| None));
        assert_eq!(get("./row.loom"), found("changes/row.loom", "my row"));
        assert_eq!(get("row.loom"), found("changes/row.loom", "my row"));
        assert_eq!(get("./cell.loom"), found("app/cell.loom", "cell"));
        assert_eq!(get("./parts/row.loom"), found("app/parts/row.loom", "part"));
        refuses.set(true);
        assert_eq!(get("./row.loom"), Err("not signed".into()));
        assert_eq!(get("./cell.loom"), found("app/cell.loom", "cell"));
        for id in ["row", "cell", "new"] {
            let checked = |answer: Result<&str, &str>| {
                let answer = answer.map(str::to_owned).map_err(str::to_owned);
                text(modules.for_screen(&format!("./{id}.loom"), &|asked| (asked == id).then(|| answer.clone())))
            };
            assert_eq!(checked(Ok("new text")), found(&format!("app/{id}.loom"), "new text"));
            assert_eq!(checked(Err("no answer")), Err("no answer".into()));
        }
        fs::remove_file(files.0.join("changes/row.loom")).unwrap();
        assert_eq!(get("./row.loom"), Err(missing_module(Path::new("row.loom"))));
    }

    #[test]
    fn a_changed_screen_reads_its_own_folder_first() {
        let files = Files::new("changed", &BOTH);
        files.put("changes/own.loom", b"own");
        files.put("app/art.ase", b"art");
        let refused = Cell::new("");
        let signed = |file: &str, _: &[u8]| {
            let is_refused = !refused.get().is_empty() && file.ends_with(refused.get());
            if is_refused { Err("not signed".to_owned()) } else { Ok(()) }
        };
        let mut modules = Modules {
            served: Some(Root { path: &files.path("app"), check: &any }),
            changes: Some(Root { path: &files.path("changes"), check: &signed }),
            active: &["row".into()],
        };
        let found = |name: &str, text: &str| Ok((files.path(name), text.to_owned()));
        let is_known = |id: &str| ["row", "cell", "only"].contains(&id);
        let get = |modules: &Modules, path: &str| text(modules.for_change(path, None, &is_known));
        let missing = |name: &str| Err(missing_module(Path::new(name)));
        assert_eq!(get(&modules, "./row.loom"), found("changes/row.loom", "my row"));
        assert_eq!(get(&modules, "./cell.loom"), found("changes/cell.loom", "cell"));
        assert_eq!(get(&modules, "./only.loom"), found("changes/only.loom", "only"));
        assert_eq!(get(&modules, "./own.loom"), found("changes/own.loom", "own"));
        assert_eq!(get(&modules, "./parts/row.loom"), found("changes/parts/row.loom", "my part"));
        assert_eq!(get(&modules, "./art.ase"), missing("art.ase"));
        assert_eq!(text(modules.for_change("./cell.loom", None, &|_| false)), found("changes/cell.loom", "my cell"));
        for name in ["row.loom", "cell.loom", "own.loom"] {
            refused.set(name);
            assert_eq!(get(&modules, name), Err("not signed".into()));
        }
        refused.set("");
        modules.served = None;
        assert_eq!(get(&modules, "./row.loom"), found("changes/row.loom", "my row"));
        assert_eq!(get(&modules, "./cell.loom"), Err("no baseline module for cell.loom".into()));
        assert_eq!(get(&modules, "./only.loom"), missing("only.loom"));
        modules.changes = None;
        assert_eq!(get(&modules, "./row.loom"), Err("no module folder".into()));
    }
}
