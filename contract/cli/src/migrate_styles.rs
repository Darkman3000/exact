//! Rewrite retired syntax, scoped CSS values and type-checked record copies.
mod css;

use contract_syntax::lex_raw::{scan_raw, RawKind, RawToken};
use contract_syntax::{Attr, Expr, File, Node, Span, SyntaxError, TemplatePart};
use css::Scope;
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use std::path::{Path, PathBuf};

/// Migrate retired syntax and scoped style values in one file.
pub fn migrate_source(source: &str) -> Result<String, Vec<SyntaxError>> {
    let migrated = contract_syntax::migrate::migrate(source)?;
    if !migrated.contains("--")
        || !scan_raw(&migrated)
            .iter()
            .any(|t| t.kind == RawKind::Ident && t.text(&migrated).starts_with("--"))
    {
        return Ok(migrated);
    }
    match inline(&migrated) {
        Ok(Some(out)) => Ok(out),
        Ok(None) => Ok(migrated),
        Err(error) if migrated == source => Err(vec![error]),
        Err(error) => {
            let sites = original_sites(source, &migrated, error.span);
            Err(vec![original_location(&sites, error)])
        }
    }
}

impl crate::CompileSession {
    /// Locate child tasks against (path, original, migrated) edits.
    /// A project preview names the original lines. A file rewrite names the saved lines.
    pub fn migration_task_warnings(
        &mut self,
        input: &Path,
        edits: impl IntoIterator<Item = (PathBuf, String, String)>,
    ) -> Vec<String> {
        let input = crate::cx::contract_key(input);
        self.with_cx(|cx| {
            let (root, selected) = if input.is_dir() {
                (input, None)
            } else {
                (crate::app_root(&input).ok()?, Some(input.as_path()))
            };
            let entry = root.join("app.contract");
            let entry = selected.filter(|_| !entry.exists()).unwrap_or(&entry);
            let mut originals = BTreeMap::new();
            for (path, before, after) in edits {
                let path = crate::cx::contract_key(&path);
                if selected.is_none() && before != after {
                    originals.insert(path.clone(), (before, std::cell::OnceCell::new()));
                }
                cx.contract_overlays.insert(path, after.into());
            }
            cx.migration_target = selected.map(Path::to_owned);
            let (file, sources) = crate::sources::migration_file(cx, entry, &root)?;
            let (app, children) = file.components.split_first()?;
            if children.iter().all(|c| c.tasks.is_empty()) {
                return None;
            }
            let (misplaced, mut errors) = contract_syntax::inline::misplaced_tasks(&file);
            for child in children {
                let name = child.declared_name();
                for task in child.tasks.iter().filter(|t| misplaced.contains(&t.span)) {
                    errors.push(task_warning(app.declared_name(), name, task));
                }
            }
            errors.sort_unstable_by(|a, b| (a.span, &a.message).cmp(&(b.span, &b.message)));
            errors.dedup();
            let mut warnings = Vec::new();
            for mut e in errors {
                let id = e.span.source_id as usize;
                let path = sources.path(e.span);
                if sources.origins[id] != crate::resolve::Origin::App
                    || selected.is_some_and(|file| file != path)
                {
                    continue;
                }
                let Ok(relative) = path.strip_prefix(&root) else {
                    continue;
                };
                if let Some((before, sites)) = originals.get(path) {
                    let sites =
                        sites.get_or_init(|| original_sites(before, &sources.texts[id], e.span));
                    e = original_location(sites, e);
                }
                let file = relative.to_string_lossy().replace('\\', "/");
                let SyntaxError { span, id, message } = e;
                warnings.push(format!("{file}:{span}: warning [{id}] {message}"));
            }
            Some(warnings)
        })
        .unwrap_or_default()
    }

    /// Migrate one file in memory, resolving record shapes under this session's import policy.
    pub fn migrate_path_source(
        &mut self,
        path: &Path,
        source: &str,
    ) -> Result<String, Vec<SyntaxError>> {
        let mut after = migrate_source(source)?;
        if !after.contains('(') {
            return Ok(after);
        }
        let Ok(mut root) = crate::app_root(path) else {
            return Ok(after);
        };
        if let Some(policy) = self.workspace_policy() {
            if !root.starts_with(policy.root()) {
                root = policy.root().to_owned();
            }
        }
        // A repaired inner copy lets the type checker validate its enclosing call.
        self.with_cx(|cx| {
            use contract_types::records::COMPILER_RECORDS;
            let mut tables = None;
            let mut tried_tables = false;
            while let Ok((file, _)) = crate::sources::load_in(cx, path, &after, &root) {
                // Check resolved calls so an import alias counts and a record
                // name in a string does not force expansion of the whole view.
                let calls = contract_syntax::scope::summary(&file).called;
                if !file.shapes.iter().any(|s| calls.contains(&s.name))
                    && !COMPILER_RECORDS.iter().any(|&name| calls.contains(name))
                {
                    break;
                }
                let Err(errors) = crate::sources::check_source_types(&file, tables.clone()) else {
                    break;
                };
                if !tried_tables && errors.iter().any(|e| e.id == "type-strings-missing") {
                    tried_tables = true;
                    tables = crate::strings::load_in(&root, path, cx.policy.as_mut())
                        .ok()
                        .flatten();
                    if tables.is_some() {
                        continue;
                    }
                }
                let edits = errors
                    .into_iter()
                    .filter(|e| e.id == "type-legacy-record-copy" && e.span.source_id == 0)
                    .filter_map(|e| crate::edits::record_copy_replacement(&after, e.span))
                    .collect();
                if crate::edits::apply_replacements(&mut after, edits) == 0 {
                    break;
                }
            }
        });
        Ok(after)
    }
}

fn task_warning(root: &str, child: &str, task: &contract_syntax::Task) -> SyntaxError {
    let name = &task.name;
    let gate = task.gate.as_ref().map_or("", |_| " && (gate)");
    let key = task.key.as_ref().map_or("", |_| " key=oldKey");
    SyntaxError {
        id: "syntax-child-request-place",
        span: task.span,
        message: format!(
            "Move `task {name}`, its action and state from `{child}` to the root `{root}`. \
             Use `task {name} when visible{gate}{key}:` with the child's visibility and any original condition and key. \
             Pass values and actions as props. Independent timers need separate state and a root task per instance."
        ),
    }
}

fn inline(migrated: &str) -> Result<Option<String>, SyntaxError> {
    let file = contract_syntax::parse_source_partial_raw(migrated, 0)
        .map_err(|mut p| p.errors.remove(0))?;
    for style in &file.styles {
        for attr in style.attrs.iter().chain(&style.media) {
            if property_name(&attr.name).starts_with("--") {
                return Err(manual(attr.span, "move the declaration from the reusable style to its owning element or app design"));
            }
        }
    }
    let mut editor = Editor::new(migrated, &file);
    for component in file.components.iter().chain(&file.members) {
        for node in &component.view {
            editor.node(node, &mut Vec::new())?;
        }
    }
    let mut edits = editor.edits;
    if edits.is_empty() {
        return Ok(None);
    }
    edits.sort_by_key(|(range, _)| range.start);
    let mut out = String::with_capacity(migrated.len());
    let mut copied = 0;
    for (range, text) in edits {
        let before = migrated.get(copied..range.start).ok_or_else(|| {
            manual(
                Span::point(1, 1),
                "overlapping property edits need an explicit source edit",
            )
        })?;
        out.push_str(before);
        out.push_str(&text);
        copied = range.end;
    }
    out.push_str(&migrated[copied..]);
    contract_syntax::parse(&out)?;
    Ok(Some(out))
}

type Site = (u32, u32);

// Slate conversion can insert whole lines. Match repeated declarations by
// order when their counts match. Index both kinds together because
// the first warning in a file can point to either a state or a task.
fn original_sites(before: &str, after: &str, at: Span) -> BTreeMap<Site, Site> {
    let new = scan_raw(after);
    let Some(token) = new.iter().find(|t| (t.line, t.col) == (at.line, at.col)) else {
        return BTreeMap::new();
    };
    let spelling = token.text(after);
    let members = token.kind == RawKind::Ident && matches!(spelling, "task" | "state");
    let names = if members {
        &["task", "state"][..]
    } else {
        std::slice::from_ref(&spelling)
    };
    let sites = |text: &str, tokens: &[RawToken], name: &str| {
        let mut sites = Vec::new();
        let mut start = true;
        for t in tokens.iter().filter(|t| t.kind != RawKind::Whitespace) {
            if start && t.kind == token.kind && t.text(text) == name {
                sites.push((t.line, t.col));
            }
            start = !members
                || matches!(t.kind, RawKind::Newline | RawKind::Slashdash | RawKind::Bom)
                || matches!(t.text(text), "{" | "}" | ";");
        }
        sites
    };
    let old = scan_raw(before);
    let mut map = BTreeMap::new();
    for name in names {
        let from = sites(before, &old, name);
        let to = sites(after, &new, name);
        let repeat = members || (token.kind == RawKind::Ident && name.starts_with("--"));
        if from.len() == to.len() && (repeat || from.len() == 1) {
            map.extend(to.into_iter().zip(from));
        }
    }
    map
}

fn original_location(sites: &BTreeMap<Site, Site>, mut error: SyntaxError) -> SyntaxError {
    let at = error.span;
    if let Some(&(line, col)) = sites.get(&(at.line, at.col)) {
        error.span = Span::at(line, col, col + (at.end_col - at.col), 0);
        return error;
    }
    error.message = format!(
        "At line {}, column {} after the syntax conversion, {}",
        at.line, at.col, error.message
    );
    error.span = Span::point(1, 1);
    error
}

fn manual(span: Span, reason: impl AsRef<str>) -> SyntaxError {
    SyntaxError {
        id: "migrate-scoped-property",
        message: reason.as_ref().to_owned(),
        span,
    }
}

fn property_name(name: &str) -> &str {
    name.split_once(' ').map_or(name, |(_, row)| row)
}

fn literal(expr: &Expr) -> Option<&str> {
    match expr {
        Expr::Str(s, _) => Some(s),
        Expr::Template(parts, _) => match parts.as_slice() {
            [] => Some(""),
            [TemplatePart::Text(s)] => Some(s),
            _ => None,
        },
        _ => None,
    }
}

struct Editor<'a> {
    source: &'a str,
    file: &'a File,
    lines: Vec<usize>,
    edits: Vec<(Range<usize>, String)>,
    remaining: usize,
}

impl<'a> Editor<'a> {
    fn new(source: &'a str, file: &'a File) -> Self {
        Self {
            source,
            file,
            lines: std::iter::once(0)
                .chain(source.match_indices('\n').map(|(at, _)| at + 1))
                .collect(),
            edits: Vec::new(),
            remaining: css::MAX_SUBSTITUTION_BYTES,
        }
    }

    fn range(&self, span: Span) -> Range<usize> {
        let line = self.lines[span.line as usize - 1];
        line + span.col as usize - 1..line + span.end_col as usize - 1
    }

    fn remove(&mut self, attr: &Attr) -> Result<(), SyntaxError> {
        let end = self
            .file
            .names
            .extents
            .get(&attr.span)
            .ok_or_else(|| manual(attr.span, "move this declaration onto its element"))?;
        let mut start = self.range(attr.span).start;
        let mut end = self.range(*end).end;
        let declaration = &self.source[start..end];
        if declaration.contains("//")
            && scan_raw(declaration)
                .iter()
                .any(|t| t.kind == RawKind::Comment)
        {
            return Err(manual(
                attr.span,
                "move the comment outside the declaration before inlining its value",
            ));
        }
        let leading = self.source[..start].trim_end_matches([' ', '\t']).len();
        let trailing = end + self.source[end..].len()
            - self.source[end..].trim_start_matches([' ', '\t']).len();
        if (leading == 0 || self.source[..leading].ends_with('\n'))
            && self.source[trailing..].starts_with(['\r', '\n'])
        {
            start = leading;
            end = trailing
                + if self.source[trailing..].starts_with("\r\n") {
                    2
                } else {
                    1
                };
        } else if leading > 0 && !self.source[..leading].ends_with('\n') {
            start = leading;
        }
        self.edits.push((start..end, String::new()));
        Ok(())
    }

    fn node(&mut self, node: &'a Node, scopes: &mut Vec<Scope<'a>>) -> Result<(), SyntaxError> {
        let attrs = match node {
            Node::Element { attrs, .. }
            | Node::WithStyle { attrs, .. }
            | Node::Section { attrs, .. } => attrs.as_slice(),
            Node::Use { .. } | Node::Slot { .. } | Node::Children { .. } if !scopes.is_empty() => {
                return Err(manual(
                    node.span(),
                    "pass the inherited value to this component or slot explicitly",
                ))
            }
            _ => &[],
        };
        for a in attrs {
            if !a.name.starts_with("--") && property_name(&a.name).starts_with("--") {
                return Err(manual(
                    a.span,
                    "make the state-dependent declaration explicit in each affected style",
                ));
            }
        }
        let declarations: Vec<_> = attrs.iter().filter(|a| a.name.starts_with("--")).collect();
        let local = !declarations.is_empty();
        if local {
            if !matches!(node, Node::Element { .. }) {
                return Err(manual(
                    declarations[0].span,
                    "declare the property on its owning element",
                ));
            }
            scopes.push(Scope::new());
            define(&declarations, scopes, &mut self.remaining)?;
            for declaration in declarations {
                self.remove(declaration)?;
            }
        }
        if !scopes.is_empty() {
            if matches!(node, Node::Element { tag, .. } if tag == "outlet") {
                return Err(manual(
                    node.span(),
                    "pass the inherited value into the routed component at this outlet",
                ));
            }
            for attr in attrs {
                if matches!(
                    attr.name.as_str(),
                    "class" | "style" | contract_syntax::ast::STYLE_LIST_ATTR
                ) {
                    return Err(manual(attr.span, "make the referenced style's inherited values explicit before migrating this element"));
                }
                let row = property_name(&attr.name);
                if contract_lower::tags::style(row) {
                    self.expression(&attr.value, scopes)?;
                }
            }
        }
        for child in node.children() {
            self.node(child, scopes)?;
        }
        if local {
            scopes.pop();
        }
        Ok(())
    }

    fn expression(&mut self, e: &Expr, scopes: &[Scope<'_>]) -> Result<(), SyntaxError> {
        if let Some(text) = literal(e) {
            let span = e.span();
            let value = css::resolve(text, scopes, false, &mut self.remaining)
                .map_err(|why| manual(span, why))?;
            if value.changed {
                self.edits.push((
                    self.range(span),
                    serde_json::to_string(&value.text).expect("string is JSON"),
                ));
            }
            return Ok(());
        }
        match e {
            Expr::Ternary(_, yes, no, _) | Expr::Match { some: yes, none: no, .. } => {
                self.expression(yes, scopes)?;
                self.expression(no, scopes)?;
            }
            Expr::EnumMatch { arms, .. } => {
                for arm in arms { self.expression(&arm.body, scopes)?; }
            }
            Expr::Number(..) | Expr::Bool(..) | Expr::None(_) => {}
            _ => return Err(manual(e.span(), "make the computed style's possible CSS values explicit before replacing inherited properties")),
        }
        Ok(())
    }
}

fn define<'a>(
    attrs: &[&'a Attr],
    scopes: &mut [Scope<'a>],
    remaining: &mut usize,
) -> Result<(), SyntaxError> {
    let mut pending = BTreeMap::new();
    for a in attrs {
        let text = match (literal(&a.value), &a.value) {
            (Some(text), _) => text.to_owned(),
            (_, Expr::Number(value, _)) => value.to_string(),
            _ => {
                return Err(manual(
                    a.span,
                    format!("pass the computed value of {} explicitly", a.name),
                ))
            }
        };
        let value =
            css::resolve(&text, &[], false, remaining).map_err(|why| manual(a.span, why))?;
        pending.insert(a.name.as_str(), (a.span, text, value.reads));
    }
    // A declaration inherits its parent's computed value. A declaration on
    // this element shadows it even when the new declaration is later in source.
    let mut dependents = BTreeMap::<String, Vec<&str>>::new();
    let names: BTreeSet<_> = pending.keys().copied().collect();
    let mut ready = Vec::new();
    for (&name, (_, _, reads)) in &mut pending {
        reads.retain(|read| names.contains(read.as_str()));
        for read in &*reads {
            dependents.entry(read.clone()).or_default().push(name);
        }
        if reads.is_empty() {
            ready.push(name);
        }
    }
    while let Some(name) = ready.pop() {
        let (span, text, _) = pending.remove(name).unwrap();
        let value =
            css::resolve(&text, scopes, true, remaining).map_err(|why| manual(span, why))?;
        scopes.last_mut().unwrap().insert(name, value);
        for user in dependents.remove(name).unwrap_or_default() {
            let (_, _, reads) = pending.get_mut(user).unwrap();
            reads.remove(name);
            if reads.is_empty() {
                ready.push(user);
            }
        }
    }
    if let Some((name, (span, _, _))) = pending.first_key_value() {
        return Err(manual(
            *span,
            format!("{name} depends on a property cycle; resolve its value before migration"),
        ));
    }
    Ok(())
}

#[test]
fn migration_skips_record_checks_when_a_view_only_mentions_a_type() {
    use crate::sources::LOADS;
    let root = std::env::temp_dir().join(format!("migrate-view-{}", std::process::id()));
    std::fs::create_dir_all(root.join("strings")).unwrap();
    std::fs::write(root.join("strings/en.json"), r#"{"label":"Time"}"#).unwrap();
    let src = r#"type Extra = { amount: number }
component App:
  view:
    column:
      text("MediaMetadata")
      text(t("label"))
"#;
    LOADS.set(0);
    let mut session = crate::CompileSession::new();
    let path = root.join("app.contract");
    let result = session.migrate_path_source(&path, src);
    let loads = LOADS.get();
    let builtin = "fn copy(m: MediaMetadata) -> MediaMetadata = MediaMetadata(m)\n";
    let edited = session.migrate_path_source(&path, builtin);
    std::fs::remove_dir_all(root).unwrap();
    assert_eq!(result.unwrap(), src);
    assert_eq!(edited.unwrap(), builtin.replace("MediaMetadata(m)", "m"));
    // Looking for record copies used to reload the view with its translations.
    assert_eq!(loads, 1);
}
