// SPDX-License-Identifier: MIT OR Apache-2.0
//! Collects documentation facts from Lean sources through `tpt-lean-syntax`.

use serde::Serialize;
use std::collections::{BTreeSet, HashMap};
use std::path::Path;
use tpt_lean_adapter::sidecar::SidecarReport;
use tpt_lean_core::{Error, ErrorCode, Result};
use tpt_lean_index::Index;
use tpt_lean_index::{collect_lean_files, default_scan_roots};
use tpt_lean_syntax::parse;

/// Package label used for the project itself (see `tpt_lean_index::default_scan_roots`).
pub const PROJECT_PACKAGE: &str = "project";

/// Maximum characters of a signature kept in the model.
const SIGNATURE_LIMIT: usize = 600;

/// Documentation facts for a project and, optionally, its packages.
#[derive(Debug, Clone, Serialize)]
pub struct Model {
    pub project: String,
    pub packages: Vec<String>,
    pub modules: Vec<ModuleInfo>,
    pub declarations: Vec<DeclInfo>,
    pub imports: Vec<ImportEdge>,
    /// Every namespace that holds a declaration, plus all of its dotted prefixes, sorted.
    pub namespaces: Vec<String>,
}

/// One Lean source file.
#[derive(Debug, Clone, Serialize)]
pub struct ModuleInfo {
    /// Module name derived from the path relative to the package root (`Foo/Bar.lean` -> `Foo.Bar`).
    pub name: String,
    pub package: String,
    /// Path relative to the package root, with `/` separators.
    pub file: String,
    pub declarations: usize,
    pub imports: Vec<String>,
}

/// One top-level declaration.
#[derive(Debug, Clone, Serialize)]
pub struct DeclInfo {
    pub name: String,
    pub short_name: Option<String>,
    pub kind: String,
    pub namespace: String,
    /// Index into `Model::modules`.
    pub module: usize,
    /// 1-based line of the declaration keyword.
    pub line: usize,
    pub docstring: Option<String>,
    pub is_private: bool,
    /// Declaration text up to the first `:=`, truncated.
    pub signature: String,
}

/// An `import` edge from a module to another module name.
#[derive(Debug, Clone, Serialize)]
pub struct ImportEdge {
    /// Index into `Model::modules`.
    pub from: usize,
    pub to: String,
    /// Index into `Model::modules` when the target is one of the documented modules.
    pub resolved: Option<usize>,
}

/// A model plus the raw source text of each module, indexed like `Model::modules`.
pub struct Collected {
    pub model: Model,
    pub sources: Vec<String>,
}

/// Serialize a model as pretty JSON.
pub fn to_json(model: &Model) -> Result<String> {
    serde_json::to_string_pretty(model)
        .map_err(|e| Error::new(ErrorCode::Internal, format!("json export failed: {e}")))
}

/// Walk the project (and its `.lake/packages` when `include_deps`) and extract documentation facts.
pub fn collect(project_root: &Path, include_deps: bool) -> Result<Collected> {
    let roots = default_scan_roots(project_root, include_deps);
    let mut modules = Vec::new();
    let mut sources = Vec::new();
    let mut declarations = Vec::new();
    let mut raw_imports: Vec<(usize, String)> = Vec::new();

    for root in &roots {
        for (rel, abs) in collect_lean_files(&root.path)? {
            let src = std::fs::read_to_string(&abs).map_err(|e| Error::from(e).with_path(&abs))?;
            let parsed = parse(&src);
            let idx = modules.len();
            for imp in &parsed.imports {
                raw_imports.push((idx, imp.module.clone()));
            }
            for sym in &parsed.symbols {
                declarations.push(DeclInfo {
                    name: sym.name.clone(),
                    short_name: sym.short_name.clone(),
                    kind: sym.kind.clone(),
                    namespace: sym.namespace.clone(),
                    module: idx,
                    line: sym.line,
                    docstring: sym.docstring.clone(),
                    is_private: sym.is_private,
                    signature: signature(sym.range.text(&src)),
                });
            }
            modules.push(ModuleInfo {
                name: module_name(&rel),
                package: root.package.clone(),
                file: rel,
                declarations: parsed.symbols.len(),
                imports: parsed.imports.iter().map(|i| i.module.clone()).collect(),
            });
            sources.push(src);
        }
    }

    // First module with a given name wins; the project is scanned before its packages.
    let mut by_name: HashMap<&str, usize> = HashMap::new();
    for (i, m) in modules.iter().enumerate() {
        by_name.entry(m.name.as_str()).or_insert(i);
    }
    let imports = raw_imports
        .iter()
        .map(|(from, to)| ImportEdge {
            from: *from,
            to: to.clone(),
            resolved: by_name.get(to.as_str()).copied(),
        })
        .collect();

    let model = Model {
        project: project_name(project_root),
        packages: roots.iter().map(|r| r.package.clone()).collect(),
        namespaces: namespace_prefixes(&declarations),
        modules,
        declarations,
        imports,
    };
    Ok(Collected { model, sources })
}

/// Build the model from an index that has been refreshed, without parsing the sources. Modules,
/// declarations, imports and namespaces come from the index. Only the source text (for the source
/// pages) is read from disk. Declarations carry the index's facts, so `signature` is `kind name`:
/// the index does not store declaration headers. Packages other than the project are included only
/// with `include_deps`.
pub fn collect_from_index(project_root: &Path, index: &Index, include_deps: bool) -> Result<Collected> {
    let roots = index.package_roots()?;
    let include = |package: &str| include_deps || package == "project";

    let mut files: Vec<(String, String)> = index
        .file_indexed_at()?
        .into_keys()
        .filter(|(package, _)| include(package))
        .collect();
    files.sort();
    let mut modules = Vec::new();
    let mut sources = Vec::new();
    let mut module_of: HashMap<(String, String), usize> = HashMap::new();
    for (package, rel) in files {
        module_of.insert((package.clone(), rel.clone()), modules.len());
        let source = roots
            .get(&package)
            .and_then(|root| std::fs::read_to_string(root.join(&rel)).ok())
            .unwrap_or_default();
        modules.push(ModuleInfo {
            name: module_name(&rel),
            package,
            file: rel,
            declarations: 0,
            imports: Vec::new(),
        });
        sources.push(source);
    }

    let mut declarations = Vec::new();
    for sym in index.indexed_symbols()? {
        if !include(&sym.package) {
            continue;
        }
        let Some(&idx) = module_of.get(&(sym.package.clone(), sym.file.clone())) else {
            continue;
        };
        declarations.push(DeclInfo {
            signature: format!("{} {}", sym.kind, sym.name),
            name: sym.name,
            short_name: sym.short_name,
            kind: sym.kind,
            namespace: sym.namespace,
            module: idx,
            line: usize::try_from(sym.line).unwrap_or(0),
            docstring: sym.docstring,
            is_private: sym.is_private,
        });
        modules[idx].declarations += 1;
    }

    let mut raw_imports: Vec<(usize, String)> = Vec::new();
    for (package, rel, module) in index.indexed_imports()? {
        if !include(&package) {
            continue;
        }
        if let Some(&idx) = module_of.get(&(package, rel)) {
            modules[idx].imports.push(module.clone());
            raw_imports.push((idx, module));
        }
    }
    // First module with a given name wins, as in `collect`.
    let mut by_name: HashMap<&str, usize> = HashMap::new();
    for (i, m) in modules.iter().enumerate() {
        by_name.entry(m.name.as_str()).or_insert(i);
    }
    let imports = raw_imports
        .iter()
        .map(|(from, to)| ImportEdge {
            from: *from,
            to: to.clone(),
            resolved: by_name.get(to.as_str()).copied(),
        })
        .collect();
    let mut packages: Vec<String> = roots.keys().filter(|p| include(p)).cloned().collect();
    packages.sort();
    let model = Model {
        project: project_name(project_root),
        packages,
        namespaces: namespace_prefixes(&declarations),
        modules,
        declarations,
        imports,
    };
    Ok(Collected { model, sources })
}

/// The project name: the directory name of the project root.
fn project_name(project_root: &Path) -> String {
    project_root
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "project".to_string())
}

/// Every namespace that holds a declaration, plus all of its dotted prefixes, sorted.
fn namespace_prefixes(declarations: &[DeclInfo]) -> Vec<String> {
    let mut namespaces = BTreeSet::new();
    for d in declarations {
        let mut acc = String::new();
        for seg in d.namespace.split('.').filter(|s| !s.is_empty()) {
            if !acc.is_empty() {
                acc.push('.');
            }
            acc.push_str(seg);
            namespaces.insert(acc.clone());
        }
    }
    namespaces.into_iter().collect()
}

/// Build a one-module model from the Lean sidecar's declarations for `report.module`.
///
/// The sidecar reports each declaration's full name, kind, pretty type and docstring. It does not
/// report source lines, imports or namespace blocks, so: the namespace is the name without its last
/// segment, the short name is the last segment, the signature is `name : type`, and `line` is 0
/// (unknown). `source` is the module's text when it is available, and empty otherwise.
pub fn sidecar_model(project: String, report: &SidecarReport, source: String) -> Collected {
    let file = format!("{}.lean", report.module.replace('.', "/"));
    let declarations: Vec<DeclInfo> = report
        .declarations
        .iter()
        .map(|d| {
            let (namespace, short) = match d.name.rfind('.') {
                Some(i) if i > 0 && i + 1 < d.name.len() => {
                    (d.name[..i].to_string(), d.name[i + 1..].to_string())
                }
                _ => (String::new(), d.name.clone()),
            };
            DeclInfo {
                name: d.name.clone(),
                short_name: Some(short),
                kind: d.kind.clone(),
                namespace,
                module: 0,
                line: 0,
                docstring: d
                    .doc
                    .as_deref()
                    .map(str::trim)
                    .filter(|t| !t.is_empty())
                    .map(str::to_string),
                is_private: d.name.starts_with("_private"),
                signature: signature(&format!("{} : {}", d.name, d.type_)),
            }
        })
        .collect();
    let module = ModuleInfo {
        name: report.module.clone(),
        package: PROJECT_PACKAGE.to_string(),
        file,
        declarations: declarations.len(),
        imports: Vec::new(),
    };
    let model = Model {
        project,
        packages: vec![PROJECT_PACKAGE.to_string()],
        namespaces: namespace_prefixes(&declarations),
        modules: vec![module],
        declarations,
        imports: Vec::new(),
    };
    Collected {
        model,
        sources: vec![source],
    }
}

/// [`sidecar_model`] for the module at `project_root`, reading its source file when it exists.
pub fn collect_from_sidecar(project_root: &Path, report: &SidecarReport) -> Collected {
    let file = project_root.join(format!("{}.lean", report.module.replace('.', "/")));
    let source = std::fs::read_to_string(file).unwrap_or_default();
    sidecar_model(project_name(project_root), report, source)
}

/// `Foo/Bar.lean` -> `Foo.Bar`.
fn module_name(rel: &str) -> String {
    rel.strip_suffix(".lean").unwrap_or(rel).replace('/', ".")
}

/// Declaration header: the text before the first `:=`, trimmed and truncated.
fn signature(text: &str) -> String {
    let head = match text.find(":=") {
        Some(i) => &text[..i],
        None => text,
    };
    head.chars()
        .take(SIGNATURE_LIMIT)
        .collect::<String>()
        .trim_end()
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn index_model_matches_the_declarations_it_stored() {
        let dir = std::env::temp_dir().join(format!("tpt-docgen-index-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("Geo")).unwrap();
        std::fs::write(
            dir.join("Main.lean"),
            "import Geo.Shape\n\n/-- Adds two numbers. -/\ntheorem add_two : 2 + 2 = 4 := rfl\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("Geo").join("Shape.lean"),
            "namespace Geo\ndef area (r : Nat) : Nat := r * r\nend Geo\n",
        )
        .unwrap();
        let mut index = Index::open_in_memory().unwrap();
        index
            .refresh(&tpt_lean_index::default_scan_roots(&dir, false))
            .unwrap();
        let collected = collect_from_index(&dir, &index, false).unwrap();
        let model = &collected.model;
        let names: Vec<&str> = model.modules.iter().map(|m| m.name.as_str()).collect();
        assert_eq!(names, vec!["Geo.Shape", "Main"]);
        let decl = model.declarations.iter().find(|d| d.name == "add_two").unwrap();
        assert_eq!(decl.kind, "theorem");
        assert_eq!(decl.docstring.as_deref(), Some("Adds two numbers."));
        assert_eq!(decl.line, 4);
        assert_eq!(model.namespaces, vec!["Geo".to_string()]);
        // Main imports Geo.Shape, which is one of the documented modules.
        let edge = model.imports.iter().find(|e| e.to == "Geo.Shape").unwrap();
        assert!(edge.resolved.is_some());
        assert_eq!(collected.sources.len(), 2);
        assert!(collected.sources.iter().any(|s| s.contains("theorem add_two")));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
