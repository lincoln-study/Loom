//! The questions of the app about its screens and modules. The app says which files may be used.

use super::Ask;
use crate::{LoomBridgeAnswer, bytes, find, keep};
use loom_compiler::{
    Record, Value,
    changes::{
        edit,
        module_catalog::{Host, SourceCatalog},
        modules::{Content, Module, Modules, Root},
        paths::path_text,
        record::object,
    },
    json,
};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::Arc,
};

struct App<'a> {
    ask: Ask<'a>,
    checks: bool,
}

struct Silence;

impl Host for App<'_> {
    type Silence = Silence;

    /// The app gets the path, a zero and the bytes. It answers one, or a zero and its reason.
    fn refusal(&self, file: &Path, data: &[u8]) -> Result<Option<String>, Silence> {
        if !self.checks {
            return Ok(None);
        }
        let asked = [path_text(file).as_bytes(), &[0], data].concat();
        match (self.ask)(1, asked).as_deref() {
            Some([1]) => Ok(None),
            Some([0, reason @ ..]) => Ok(Some(String::from_utf8_lossy(reason).into_owned())),
            _ => Err(Silence),
        }
    }

    fn is_locked(&self, screen: &str) -> Result<bool, Silence> {
        match (self.ask)(2, screen.as_bytes().to_vec()).as_deref() {
            Some([1]) => Ok(true),
            Some([0]) => Ok(false),
            _ => Err(Silence),
        }
    }
}

/// Each screen is its id, a zero, its path and a zero.
fn listed(ask: Ask<'_>) -> Option<SourceCatalog> {
    let rows = String::from_utf8(ask(3, Vec::new())?).ok()?;
    let mut fields = rows.split_terminator('\0');
    let mut screens = BTreeMap::new();
    while let Some(id) = fields.next() {
        screens.insert(id.to_owned(), PathBuf::from(fields.next()?));
    }
    let catalog = SourceCatalog::new();
    catalog.update(screens, None);
    Some(catalog)
}

/// What is known about `id`, and about every module when the answer holds until the next list of screens.
fn answer(catalog: &SourceCatalog, question: &str, id: &str, app: &App<'_>) -> Option<Record> {
    let started = catalog.generation();
    let about = |has_every_module: bool, find: &dyn Fn(&str) -> Vec<String>| {
        let is_settled = catalog.is_settled(started);
        let mut ids = if has_every_module && is_settled {
            catalog.module_ids()
        } else {
            Vec::new()
        };
        ids.push(id.to_owned());
        let answers = ids.iter().map(|id| {
            let found = find(id).iter().map(|text| Value::string(text)).collect();
            (id.as_str().into(), Value::list(found))
        });
        let answers = Value::Record(Record::from_pairs(answers));
        object(vec![
            ("answers", answers),
            ("settled", Value::Bool(is_settled)),
        ])
    };
    Some(match question {
        "modules" => about(true, &|id| {
            catalog
                .path_of(id)
                .map(|path| path_text(&path))
                .into_iter()
                .collect()
        }),
        "closure" => {
            let imported = catalog.closure_for(id, app).ok()?;
            about(false, &|_| imported.iter().cloned().collect())
        }
        "importers" => {
            let importers = catalog.importers_for(app).ok()?;
            about(true, &|id| importers.get(id).cloned().unwrap_or_default())
        }
        "locks" => {
            let reasons = catalog.lock_reasons_for(app).ok()?;
            about(true, &|id| reasons.get(id).cloned().into_iter().collect())
        }
        _ => return None,
    })
}

fn text_of(ask: Ask<'_>, kind: u32) -> Option<String> {
    String::from_utf8(ask(kind, Vec::new())?).ok()
}

fn kept(id: &Value) -> Option<Arc<SourceCatalog>> {
    let Value::Int(id) = id else { return None };
    find(u64::try_from(*id).ok()?)
}

fn app<'a>(config: &Record, ask: Ask<'a>) -> App<'a> {
    let checks = config.get("checks") == Some(&Value::Bool(true));
    App { ask, checks }
}

pub(super) fn request(config: &Record, ask: Ask<'_>) -> LoomBridgeAnswer {
    let Some(id) = config.get("catalog") else {
        return keep(|_: &SourceCatalog| 1, || listed(ask));
    };
    bytes(|| {
        let question = config.get("question").and_then(Value::as_str)?;
        let about = text_of(ask, 3)?;
        let answer = answer(&*kept(id)?, question, &about, &app(config, ask))?;
        let mut out = String::new();
        json::write_value(&Value::Record(answer), &mut out);
        Some(out.into_bytes())
    })
}

/// The names of the changed modules in a folder, with a slash between them.
pub(super) fn changed(config: &Record, ask: Ask<'_>) -> Option<Vec<u8>> {
    let folder = text_of(ask, 3)?;
    let ids = kept(config.get("catalog")?)?.changed_modules(Path::new(&folder));
    Some(ids.join("/").into_bytes())
}

/// What an import gets: of a `shipped` screen, which may name a module that is `checked`, or of a changed one. The app
/// gives the text of the checked module, and it says whether it knows a module that a changed screen imports.
fn module(config: &Record, ask: Ask<'_>) -> Option<Result<Module, String>> {
    let text = |name| config.get(name).and_then(Value::as_str);
    let (app, folder) = (app(config, ask), edit::folder(config));
    let unchecked = |name: &str| format!("{name} can't be checked");
    let allowed = |file: &str, data: &[u8]| match app.refusal(Path::new(file), data) {
        Ok(reason) => reason.map_or(Ok(()), Err),
        Err(Silence) => Err(unchecked(file)),
    };
    let accepted =
        |file: &str, data: &[u8]| folder.rejection(Path::new(file), data).map_or(Ok(()), Err);
    let active = text("active").unwrap_or_default().split_terminator('/');
    let active: Vec<String> = active.map(str::to_owned).collect();
    let served = text("served").map(|path| Root {
        path,
        check: &allowed,
    });
    let changes = text("folder").map(|path| Root {
        path,
        check: &accepted,
    });
    let modules = Modules {
        served,
        changes,
        active: &active,
    };
    let asked = text_of(ask, 3)?;
    let (path, importer) = match asked.split_once('\0') {
        Some((path, importer)) => (path, Some(importer)),
        None => (asked.as_str(), None),
    };
    if config.get("shipped") == Some(&Value::Bool(true)) {
        let new = |id: &str| {
            let is_checked = text("checked") == Some(id);
            is_checked.then(|| text_of(ask, 2).ok_or_else(|| unchecked(id)))
        };
        return Some(modules.for_screen(path, &new));
    }
    let is_known = |id: &str| ask(2, id.as_bytes().to_vec()).as_deref() != Some(&[0]);
    Some(modules.for_change(path, importer, &is_known))
}

/// A one, the id of the module, a zero and its text; a two before the bytes of a picture; a zero and the reason.
pub(super) fn import(config: &Record, ask: Ask<'_>) -> Option<Vec<u8>> {
    let (kind, id, mut reply) = match module(config, ask)? {
        Err(reason) => return Some([&[0], reason.as_bytes()].concat()),
        Ok(Module { id, content }) => match content {
            Content::Text(text) => (1, id, text.into_bytes()),
            Content::Picture(data) => (2, id, data),
        },
    };
    reply.splice(0..0, [&[kind], id.as_bytes(), &[0]].concat());
    Some(reply)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{DONE, LoomBridgeAnswer, REFUSED_ANSWER, compiler::request};
    use std::{cell::Cell, fs};

    fn said(answer: LoomBridgeAnswer) -> Value {
        assert_eq!(answer.state, DONE);
        let said = json::read(&find::<Vec<u8>>(answer.id).unwrap(), usize::MAX, 8, true).unwrap();
        assert!(crate::free(answer.id));
        said
    }

    fn about(kept: u64, question: &str, id: &str, app: Ask<'_>) -> LoomBridgeAnswer {
        let input = format!(
            r#"{{"operation":"catalog","catalog":{kept},"question":"{question}","checks":true}}"#
        );
        request(input.as_bytes(), &|kind, asked| match kind {
            3 => Some(id.as_bytes().to_vec()),
            _ => app(kind, asked),
        })
    }

    fn listing(folder: &Path, screens: impl IntoIterator<Item = String>) -> u64 {
        let row = |id: String| {
            let path = path_text(&folder.join(format!("{id}.loom")));
            format!("{id}\0{path}\0")
        };
        let rows: String = screens.into_iter().map(row).collect();
        let listed = request(br#"{"operation":"catalog"}"#, &|kind, _| {
            (kind == 3).then(|| rows.clone().into_bytes())
        });
        assert_eq!(listed.state, DONE);
        listed.id
    }

    fn folder(name: &str, files: &[(&str, &str)]) -> PathBuf {
        let folder =
            std::env::temp_dir().join(format!("loom-catalog-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).unwrap();
        for (id, text) in files {
            fs::write(folder.join(format!("{id}.loom")), text).unwrap();
        }
        folder.canonicalize().unwrap()
    }

    fn record(pairs: &[(&str, &[&str])], is_settled: bool) -> Value {
        let list =
            |texts: &[&str]| Value::list(texts.iter().map(|text| Value::string(text)).collect());
        let answers = object(pairs.iter().map(|(id, texts)| (*id, list(texts))).collect());
        Value::Record(object(vec![
            ("answers", Value::Record(answers)),
            ("settled", Value::Bool(is_settled)),
        ]))
    }

    const SOURCES: [(&str, &str); 4] = [
        ("news", "import \"./row.loom\""),
        ("vault", "import \"./safe.loom\"\nmeta sensitive = true"),
        ("row", ""),
        ("safe", ""),
    ];

    #[test]
    fn the_app_lists_its_screens_and_asks_about_them() {
        let folder = folder("asked", &SOURCES);
        let kept = listing(&folder, ["news", "vault"].map(str::to_owned));
        let can_read = Cell::new(false);
        let news = [
            path_text(&folder.join("news.loom")).as_bytes(),
            &[0],
            SOURCES[0].1.as_bytes(),
        ]
        .concat();
        let app = |kind: u32, asked: Vec<u8>| match kind {
            1 if can_read.get() || asked != news => Some(vec![1]),
            1 => Some(b"\0not signed".to_vec()),
            2 => Some(vec![(asked == b"news").into()]),
            _ => None,
        };
        let row = path_text(&folder.join("row.loom"));
        let safe = path_text(&folder.join("safe.loom"));
        let modules = said(about(kept, "modules", "", &app));
        assert_eq!(
            modules,
            record(&[("", &[]), ("row", &[&row]), ("safe", &[&safe])], true)
        );
        assert_eq!(
            said(about(kept, "importers", "row", &app)),
            record(&[("row", &[])], false)
        );
        can_read.set(true);
        assert_eq!(
            said(about(kept, "closure", "news", &app)),
            record(&[("news", &["row"])], false)
        );
        assert_eq!(
            said(about(kept, "closure", "news", &app)),
            record(&[("news", &["row"])], true)
        );
        let importers = said(about(kept, "importers", "row", &app));
        assert_eq!(
            importers,
            record(&[("row", &["news"]), ("safe", &["vault"])], true)
        );
        let reasons = [
            "row is part of news, a locked screen, and can't be changed",
            "safe is part of vault, a sensitive screen, and can't be changed",
        ];
        let locks = said(about(kept, "locks", "news", &app));
        assert_eq!(
            locks,
            record(
                &[
                    ("news", &[]),
                    ("row", &[reasons[0]]),
                    ("safe", &[reasons[1]])
                ],
                true
            )
        );
        assert_eq!(
            said(about(kept, "locks", "row", &|_, _| None)),
            record(&[("row", &[reasons[0]]), ("safe", &[reasons[1]])], true)
        );
        assert!(crate::free(kept) && !crate::free(kept));
        assert_eq!(about(kept, "closure", "news", &app), REFUSED_ANSWER);
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn a_question_that_the_app_does_not_answer_has_no_answer() {
        let folder = folder("silent", &SOURCES);
        let kept = listing(&folder, ["news", "vault"].map(str::to_owned));
        for rows in [None, Some(b"news\0".to_vec()), Some(vec![0xFF, 0, b'a', 0])] {
            let list = request(br#"{"operation":"catalog"}"#, &|_, _| rows.clone());
            assert_eq!(list, REFUSED_ANSWER);
        }
        let wrong = [
            None,
            Some(vec![]),
            Some(vec![2]),
            Some(vec![1, 0]),
            Some(vec![b'a', 0]),
        ];
        for wrong in &wrong {
            for question in ["closure", "importers", "locks"] {
                assert_eq!(
                    about(kept, question, "news", &|_, _| wrong.clone()),
                    REFUSED_ANSWER
                );
            }
        }
        for wrong in &wrong {
            let app = |kind: u32, _| match kind {
                1 => Some(vec![1]),
                _ => wrong.clone(),
            };
            assert_eq!(about(kept, "locks", "row", &app), REFUSED_ANSWER);
        }
        assert_eq!(about(kept, "others", "row", &|_, _| None), REFUSED_ANSWER);
        assert!(crate::free(kept));
        fs::remove_dir_all(&folder).unwrap();
    }

    fn bytes_of(answer: LoomBridgeAnswer) -> Vec<u8> {
        assert_eq!(answer.state, DONE);
        let bytes = find::<Vec<u8>>(answer.id).unwrap().to_vec();
        assert!(crate::free(answer.id));
        bytes
    }

    #[test]
    fn the_changed_modules_of_a_folder_are_named_without_asking_the_app() {
        let folder = folder("changed", &SOURCES);
        let kept = listing(&folder, ["news", "vault"].map(str::to_owned));
        let changes = folder.join("changes");
        fs::create_dir(&changes).unwrap();
        for name in ["safe.loom", "row.loom", "news.loom", "other.loom"] {
            fs::write(changes.join(name), "").unwrap();
        }
        let input = format!(r#"{{"operation":"changedModules","catalog":{kept}}}"#);
        let names = |folder: &Path| {
            let path = path_text(folder).into_bytes();
            request(input.as_bytes(), &|kind, _| {
                (kind == 3).then(|| path.clone())
            })
        };
        assert_eq!(bytes_of(names(&changes)), b"row/safe");
        assert_eq!(bytes_of(names(&folder.join("none"))), b"");
        assert!(crate::free(kept));
        assert_eq!(names(&changes), REFUSED_ANSWER);
        fs::remove_dir_all(&folder).unwrap();
    }

    /// The reply to an import, with the kinds of questions that the app got about it.
    fn import(fields: &str, asked: &str, app: Ask<'_>) -> (Vec<u8>, Vec<u32>) {
        let kinds = std::cell::RefCell::new(Vec::new());
        let input = format!(r#"{{"operation":"import",{fields}}}"#);
        let answer = request(input.as_bytes(), &|kind, about| match kind {
            3 => Some(asked.as_bytes().to_vec()),
            _ => {
                kinds.borrow_mut().push(kind);
                app(kind, about)
            }
        });
        (bytes_of(answer), kinds.take())
    }

    fn refused(reason: &str) -> Vec<u8> {
        [&[0], reason.as_bytes()].concat()
    }

    #[test]
    fn a_module_arrives_with_its_bytes_once_the_app_allows_them() {
        let folder = folder("plain", &[("news", ""), ("row", "caf\u{e9}\n\0")]);
        fs::write(folder.join("art.ase"), [0xE0, 0, 0xA5]).unwrap();
        let root = path_text(&folder);
        let module = |kind: u8, name: &str, data: &[u8]| {
            [&[kind], root.as_bytes(), name.as_bytes(), &[0], data].concat()
        };
        let text = "caf\u{e9}\n\0".as_bytes();
        let files: [(&str, Vec<u8>, &[u8]); 2] = [
            ("./row.loom", module(1, "/row.loom", text), text),
            (
                "./art.ase",
                module(2, "/art.ase", &[0xE0, 0, 0xA5]),
                &[0xE0, 0, 0xA5],
            ),
        ];
        for (path, found, data) in files {
            let open = format!(r#""served":"{root}","checks":false"#);
            let checked = format!(r#""served":"{root}","checks":true"#);
            for about in [path.to_owned(), format!("{path}\0{root}/news.loom")] {
                assert_eq!(import(&open, &about, &|_, _| None), (found.clone(), vec![]));
                let sent = [root.as_bytes(), &path.as_bytes()[1..], &[0], data].concat();
                let app = |_, about: Vec<u8>| (about == sent).then(|| vec![1]);
                assert_eq!(import(&checked, &about, &app), (found.clone(), vec![1]));
            }
            let app = |_, _| Some(b"\0not signed".to_vec());
            assert_eq!(
                import(&checked, path, &app),
                (refused("not signed"), vec![1])
            );
            for wrong in [None, Some(vec![]), Some(vec![2]), Some(vec![1, 0])] {
                let reason = format!("{root}{} can't be checked", &path[1..]);
                assert_eq!(
                    import(&checked, path, &|_, _| wrong.clone()).0,
                    refused(&reason)
                );
            }
            let reason = "module importer leaves the source directory";
            assert_eq!(
                import(&open, &format!("{path}\0/news.loom"), &|_, _| None).0,
                refused(reason)
            );
        }
        for asked in [None, Some(vec![0xFF])] {
            let input = format!(r#"{{"operation":"import","served":"{root}"}}"#);
            assert_eq!(
                request(input.as_bytes(), &|_, _| asked.clone()),
                REFUSED_ANSWER
            );
        }
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn an_import_of_a_screen_with_changes_asks_what_the_app_has() {
        let folder = folder(
            "imports",
            &[("row", "row"), ("cell", "cell"), ("only", "only"), ("", "")],
        );
        fs::create_dir(folder.join("changes")).unwrap();
        for name in ["row", "cell", "own", ""] {
            fs::write(
                folder.join(format!("changes/{name}.loom")),
                format!("my {name}"),
            )
            .unwrap();
        }
        let root = path_text(&folder);
        let fields = |signed: bool, more: &str| {
            format!(
                r#""served":"{root}","checks":true,"folder":"{root}/changes","signed":{signed},"key":"AAAA","active":"cell/own"{more}"#
            )
        };
        let found = |name: &str, text: &str| format!("\u{1}{root}/{name}\0{text}").into_bytes();
        let changed = fields(false, "");
        for says in [Some(vec![1]), Some(vec![]), None] {
            let app = |kind: u32, _| {
                if kind == 1 {
                    Some(vec![1])
                } else {
                    says.clone()
                }
            };
            let get = |path: &str| import(&changed, path, &app);
            assert_eq!(
                get("./row.loom"),
                (found("changes/row.loom", "row"), vec![2, 1])
            );
            assert_eq!(
                get("./cell.loom"),
                (found("changes/cell.loom", "my cell"), vec![])
            );
            assert_eq!(
                get("./only.loom"),
                (found("changes/only.loom", "only"), vec![1])
            );
        }
        let own = |_, about: Vec<u8>| (about == b"row").then(|| vec![0]);
        let mine = (found("changes/row.loom", "my row"), vec![2]);
        assert_eq!(import(&changed, "./row.loom", &own), mine);
        assert_eq!(
            import(&fields(true, ""), "./row.loom", &own),
            (refused("not signed"), vec![])
        );
        let shipped = fields(false, r#","shipped":true,"checked":"cell""#);
        let app = |kind: u32, _| Some(if kind == 1 { vec![1] } else { b"new".to_vec() });
        let get = |path: &str| import(&shipped, path, &app);
        assert_eq!(get("./row.loom"), (found("row.loom", "row"), vec![1]));
        assert_eq!(
            get("./own.loom"),
            (found("changes/own.loom", "my own"), vec![])
        );
        assert_eq!(get("./cell.loom"), (found("cell.loom", "new"), vec![2]));
        let unused = shipped.replace("cell/own", "");
        assert_eq!(
            import(&unused, "./.loom", &app),
            (found(".loom", ""), vec![1])
        );
        for wrong in [None, Some(vec![0xFF])] {
            let reply = import(&shipped, "./cell.loom", &|_, _| wrong.clone());
            assert_eq!(reply, (refused("cell can't be checked"), vec![2]));
        }
        fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn ten_thousand_screens_are_listed_at_once() {
        let folder = folder(
            "many",
            &[("row", ""), ("screen9999", "import \"./row.loom\"")],
        );
        let kept = listing(&folder, (0..10_000).map(|n| format!("screen{n}")));
        let app = |kind: u32, _| (kind == 1).then(|| vec![1]);
        let importers = said(about(kept, "importers", "row", &app));
        assert_eq!(importers, record(&[("row", &["screen9999"])], false));
        assert!(crate::free(kept));
        fs::remove_dir_all(&folder).unwrap();
    }
}
