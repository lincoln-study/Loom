use crate::files;
use loom_compiler::{Lexer, Token, TokenKind};
use std::{
    collections::{BTreeMap, HashSet},
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
    process::Command,
};

pub type Page = (String, PathBuf);

fn import_target(path: &Path, root: &Path) -> Option<PathBuf> {
    let mut prefix = path;
    let mut missing = Vec::new();
    loop {
        match prefix.canonicalize() {
            Ok(mut target) => {
                if !missing.is_empty() && !target.starts_with(root) {
                    return None;
                }
                target.extend(missing.into_iter().rev());
                return Some(target);
            }
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(_) => return None,
        }
        if prefix != path {
            match prefix.symlink_metadata() {
                Err(error) if error.kind() == ErrorKind::NotFound => {}
                _ => return None,
            }
        }
        missing.push(prefix.file_name()?);
        prefix = prefix.parent()?;
    }
}

fn imported_path(tokens: &[Token]) -> Option<&str> {
    let (keyword, arguments) = tokens.split_first()?;
    if !matches!(&keyword.kind, TokenKind::Ident(name) if name == "import") {
        return None;
    }
    let literal = match arguments {
        [
            Token {
                kind: TokenKind::Ident(_),
                ..
            },
            Token {
                kind: TokenKind::Ident(from),
                ..
            },
            literal,
            ..,
        ] if from == "from" => literal,
        [literal, ..] => literal,
        [] => return None,
    };
    match &literal.kind {
        TokenKind::String(path) if path.ends_with(".loom") && literal.interpolations.is_empty() => {
            Some(path)
        }
        _ => None,
    }
}

fn documents(root: &Path) -> Result<BTreeMap<String, PathBuf>, String> {
    let mut docs = BTreeMap::new();
    let mut dirs = vec![root.to_owned()];
    while let Some(base) = dirs.pop() {
        for entry in fs::read_dir(base).map_err(|e| e.to_string())?.flatten() {
            let name = entry.file_name();
            let Some(name) = name.to_str() else { continue };
            if name.starts_with('.') {
                continue;
            }
            let path = entry.path();
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if kind.is_dir() {
                dirs.push(path)
            } else if kind.is_file()
                && name.ends_with(".loom")
                && !name.ends_with(".mock.loom")
                && !name.ends_with(".test.loom")
            {
                let key = path
                    .strip_prefix(root)
                    .unwrap()
                    .to_string_lossy()
                    .replace(std::path::MAIN_SEPARATOR, "/");
                docs.insert(key, path);
            }
        }
    }
    Ok(docs)
}

fn git(root: &Path, argv: &[&str]) -> Result<Vec<String>, String> {
    let output = Command::new("git")
        .current_dir(root)
        .args(argv)
        .output()
        .map_err(|e| e.to_string())?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).trim().to_string());
    }
    Ok(String::from_utf8(output.stdout)
        .map_err(|e| e.to_string())?
        .split_terminator('\0')
        .map(str::to_owned)
        .collect())
}

fn changes(
    root: &Path,
    rev: &str,
    pages: &mut BTreeMap<String, PathBuf>,
    host: bool,
) -> Result<(), String> {
    let mut paths = git(
        root,
        &[
            "diff",
            "--relative",
            "--no-renames",
            "--name-only",
            "-z",
            "--end-of-options",
            rev,
            "--",
        ],
    )?;
    paths.extend(git(root, &["ls-files", "-zo", "--exclude-standard"])?);
    if paths.iter().any(|s| {
        s.contains("LoomTelegram/Resources/")
            || Path::new(s).ends_with("Localizable.strings")
            || (host && s == "packages/Loom")
    }) {
        return Ok(());
    }
    let mut changed = HashSet::new();
    let mut pending = Vec::new();
    for path in paths {
        let stem = [".test.loom", ".mock.json", ".mock.loom"]
            .iter()
            .find_map(|suffix| path.strip_suffix(suffix));
        pending.push(root.join(stem.map(|s| format!("{s}.loom")).unwrap_or(path)));
    }
    let mut imports = BTreeMap::<PathBuf, Vec<&PathBuf>>::new();
    for file in pages.values() {
        let Ok(bytes) = files::bytes(file, 1 << 20, true) else {
            continue;
        };
        let source = String::from_utf8_lossy(&bytes);
        if !source.contains("import") {
            continue;
        }
        let (tokens, _) = Lexer::new(&source, 0, 1).tokens_without_invalid();
        for name in (0..tokens.len()).filter_map(|index| imported_path(&tokens[index..])) {
            let path = file.parent().unwrap().join(name);
            let target = import_target(&path, root).unwrap_or(path);
            imports.entry(target).or_default().push(file);
        }
    }
    while let Some(path) = pending.pop() {
        if changed.contains(&path) {
            continue;
        }
        if let Some(users) = imports.get(&path) {
            pending.extend(users.iter().copied().cloned())
        }
        changed.insert(path);
    }
    pages.retain(|_, p| changed.contains(p));
    Ok(())
}

pub fn select(
    root: &Path,
    host: bool,
    list: Option<&str>,
    changed: Option<&str>,
) -> Result<Vec<Page>, String> {
    let mut pages = if host {
        let mut pages = files::screens(root, false);
        pages.retain(|k, v| {
            !k.starts_with('.') && v.canonicalize().is_ok_and(|p| p.starts_with(root))
        });
        pages
    } else {
        documents(root)?
    };
    if let Some(list) = list {
        let mut seen = HashSet::new();
        return list
            .split(',')
            .map(str::trim)
            .filter(|n| seen.insert(*n))
            .map(|n| {
                pages
                    .remove_entry(n)
                    .ok_or_else(|| format!("unknown document {n}"))
            })
            .collect();
    }
    if let Some(rev) = changed {
        changes(root, rev, &mut pages, host)?
    }
    Ok(pages.into_iter().collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    struct ImportFixture(PathBuf);

    impl ImportFixture {
        fn new(case: &str) -> Self {
            let directory = std::env::temp_dir()
                .join(format!("loom-survey-import-{case}-{}", std::process::id()));
            fs::create_dir(&directory).unwrap();
            Self(directory.canonicalize().unwrap())
        }
    }

    impl Drop for ImportFixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn paths(source: &str) -> Vec<String> {
        let (tokens, _) = Lexer::new(source, 0, 1).tokens_without_invalid();
        (0..tokens.len())
            .filter_map(|index| imported_path(&tokens[index..]).map(str::to_owned))
            .collect()
    }

    #[test]
    fn finds_only_static_local_module_arguments() {
        let source = r#"
import strings
import "./plain.loom"
   import   alias /* note */ from "../parts/aliased.loom"
import embedded from "loom:defaults"
import "\(name).loom"
Text(replace("import", "keep.loom", "text"))
"#;
        assert_eq!(paths(source), ["./plain.loom", "../parts/aliased.loom"]);
    }

    #[test]
    fn keeps_an_import_before_an_unterminated_string() {
        let source = "import alias from \"./real.loom\"\nText(\"unfinished";
        assert_eq!(paths(source), ["./real.loom"]);
    }

    #[test]
    fn resolves_only_missing_normal_components_inside_the_project() {
        let fixture = ImportFixture::new("paths");
        let project = fixture.0.join("Loom");
        let pages = project.join("pages");
        fs::create_dir_all(&pages).unwrap();
        fs::write(pages.join("file.loom"), "").unwrap();

        assert_eq!(
            import_target(&pages.join("../missing/nested/page.loom"), &project),
            Some(project.join("missing/nested/page.loom"))
        );
        assert_eq!(
            import_target(&pages.join("../../outside/page.loom"), &project),
            None
        );
        assert_eq!(
            import_target(&pages.join("../missing/../page.loom"), &project),
            None
        );
        assert_eq!(
            import_target(&pages.join("file.loom/page.loom"), &project),
            None
        );
    }

    #[cfg(unix)]
    #[test]
    fn preserves_links_and_rejects_dangling_parent_links() {
        use std::os::unix::fs::symlink;

        let fixture = ImportFixture::new("links");
        let project = fixture.0.join("Loom");
        fs::create_dir_all(project.join("real/child")).unwrap();
        fs::create_dir(fixture.0.join("outside")).unwrap();
        fs::write(project.join("real/child/live.loom"), "").unwrap();
        symlink("real/child", project.join("link")).unwrap();
        symlink("absent", project.join("dangling")).unwrap();
        symlink("../outside", project.join("outside")).unwrap();

        assert_eq!(
            import_target(&project.join("link/live.loom"), &project),
            Some(project.join("real/child/live.loom"))
        );
        assert_eq!(
            import_target(&project.join("link/../gone/page.loom"), &project),
            Some(project.join("real/gone/page.loom"))
        );
        assert_eq!(
            import_target(&project.join("dangling"), &project),
            Some(project.join("dangling"))
        );
        assert_eq!(
            import_target(&project.join("dangling/page.loom"), &project),
            None
        );
        assert_eq!(
            import_target(&project.join("outside/page.loom"), &project),
            None
        );
    }
}
