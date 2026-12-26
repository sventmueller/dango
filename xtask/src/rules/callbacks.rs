//! The rules on the app's AppKit code that read single calls: the body of every block the system calls and of every
//! method of a `define_class!` class the Objective-C runtime calls is a `guarded(..)` (or `contained(..)`) call, alone or
//! before the constant it returns, so that a panic cannot unwind through the system's frames, and sizes and the views'
//! starting frame come from `ide_ui_common::style`, not from literals.

use syn::{Expr, ImplItem, Item, Stmt};

use crate::source::{Cx, Hooks, Source, Workspace, line, walk};

mod methods;

/// The block constructors of block2, whose closures the system calls.
const BLOCKS: [&str; 2] = ["RcBlock", "StackBlock"];

/// The calls whose first argument is a size, by the end of their name.
const SIZED: [&str; 5] = [
    "FontOfSize",
    "FontOfSize_weight",
    "setSpacing",
    "setCustomSpacing_afterView",
    "setPreferredMaxLayoutWidth",
];

/// The size of `style::START_FRAME`, which a view starts with before it is laid out.
const START_SIZE: (f64, f64) = (600.0, 400.0);

/// What `source`, a file of `ws`, breaks.
pub(super) fn problems(source: &Source, ws: &Workspace) -> Vec<String> {
    let mut callbacks = Callbacks {
        above: ws.above(source),
        problems: Vec::new(),
    };
    walk(source, Some(&ws.index), &mut callbacks);
    callbacks.problems
}

/// The problems the hooks find.
struct Callbacks<'w> {
    /// The file of the module above, whose helpers the methods may use.
    above: Option<&'w Source>,
    problems: Vec<String>,
}

impl Hooks for Callbacks<'_> {
    fn item(&mut self, cx: &Cx, item: &Item) {
        let Item::Impl(block) = item else {
            return;
        };
        if !cx.in_macro("define_class") {
            return;
        }
        let reader = methods::Reader::new(cx, self.above);
        for item in &block.items {
            if let ImplItem::Fn(method) = item
                && methods::is_objc_method(&method.attrs)
                && !reader.is_guarded_body(&method.block)
            {
                self.problems.push(format!(
                    "{}:{}: `{}`, which the Objective-C runtime calls, does more outside `guarded(..)` than reading \
                     values, so a panic in it would unwind through the system's frames; `is_guarded_body` in \
                     xtask/src/rules/callbacks/methods.rs lists what may stay outside",
                    cx.source.relative,
                    line(method.sig.ident.span()),
                    method.sig.ident,
                ));
            }
        }
    }

    fn expr(&mut self, cx: &Cx, expr: &Expr) {
        match expr {
            Expr::Call(call) => {
                if let Expr::Path(path) = &*call.func {
                    let resolved = cx.resolve(&path.path);
                    if let [.., kind, new] = resolved.as_slice()
                        && BLOCKS.contains(&kind.as_str())
                        && new == "new"
                    {
                        self.block(cx, call);
                    }
                    if let Some(name) = resolved.last() {
                        self.sized(cx, name, call.args.first(), line(path.path.segments[0].ident.span()));
                    }
                    if let [.., kind, new] = resolved.as_slice()
                        && kind == "NSSize"
                        && new == "new"
                    {
                        self.start_size(cx, call, line(path.path.segments[0].ident.span()));
                    }
                }
            }
            Expr::MethodCall(call) => {
                self.sized(
                    cx,
                    &call.method.to_string(),
                    call.args.first(),
                    line(call.method.span()),
                );
            }
            _ => {}
        }
    }
}

impl Callbacks<'_> {
    fn block(&mut self, cx: &Cx, call: &syn::ExprCall) {
        let guarded = match call.args.first() {
            Some(Expr::Closure(closure)) => is_guarded(cx, &closure.body),
            _ => false,
        };
        if guarded {
            return;
        }
        let relative = &cx.source.relative;
        let at = match &*call.func {
            Expr::Path(path) => line(path.path.segments[0].ident.span()),
            _ => 0,
        };
        self.problems.push(format!(
            "{relative}:{at}: the body of a block the system calls is not one `guarded(..)` call, so a panic in it \
             would unwind through the system's frames"
        ));
    }

    fn sized(&mut self, cx: &Cx, name: &str, first: Option<&Expr>, at: usize) {
        let relative = &cx.source.relative;
        if relative.ends_with("/style.rs") || !SIZED.iter().any(|sized| name.ends_with(sized)) {
            return;
        }
        if first.is_some_and(is_number) {
            self.problems.push(format!(
                "{relative}:{at}: a literal size in `{name}(..)`; take a token from ide_ui_common::style"
            ));
        }
    }

    fn start_size(&mut self, cx: &Cx, call: &syn::ExprCall, at: usize) {
        let relative = &cx.source.relative;
        let size: Vec<Option<f64>> = call.args.iter().map(number).collect();
        if !relative.ends_with("/style.rs") && size == [Some(START_SIZE.0), Some(START_SIZE.1)] {
            self.problems.push(format!(
                "{relative}:{at}: a literal starting frame; take ide_ui_common::style::START_FRAME"
            ));
        }
    }
}

/// Whether the closure body `body` is a call of a guard, or a block of nothing but one, perhaps followed by the
/// literal or constant the block returns, or empty.
fn is_guarded(cx: &Cx, body: &Expr) -> bool {
    match body {
        Expr::Block(block) => is_guarded_block(cx, &block.block),
        expr => is_guard(cx, expr),
    }
}

/// Whether `block` is empty or holds nothing but a call of a guard, perhaps followed by the literal or constant it
/// returns.
fn is_guarded_block(cx: &Cx, block: &syn::Block) -> bool {
    match block.stmts.as_slice() {
        [] => true,
        [Stmt::Expr(expr, _)] => is_guard(cx, expr),
        [
            Stmt::Expr(expr, Some(_)),
            Stmt::Expr(Expr::Lit(_) | Expr::Path(_), None),
        ] => is_guard(cx, expr),
        _ => false,
    }
}

fn is_guard(cx: &Cx, expr: &Expr) -> bool {
    matches!(expr, Expr::Call(call) if methods::is_guard_path(cx, &call.func))
}

/// The value of `expr` when it is a number literal.
fn number(expr: &Expr) -> Option<f64> {
    match expr {
        Expr::Lit(lit) => match &lit.lit {
            syn::Lit::Int(int) => int.base10_parse().ok(),
            syn::Lit::Float(float) => float.base10_parse().ok(),
            _ => None,
        },
        Expr::Cast(cast) => number(&cast.expr),
        Expr::Paren(paren) => number(&paren.expr),
        _ => None,
    }
}

fn is_number(expr: &Expr) -> bool {
    match expr {
        Expr::Lit(lit) => matches!(lit.lit, syn::Lit::Int(_) | syn::Lit::Float(_)),
        Expr::Cast(cast) => is_number(&cast.expr),
        Expr::Paren(paren) => is_number(&paren.expr),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use crate::source::snippets;

    /// The problems of `code` at `path`, which is `src/a.rs` of the app crate or a file no crate reaches.
    fn problems(path: &str, code: &str) -> Vec<String> {
        let ws = snippets(&[("src/main.rs", "mod a;\n"), (path, code)]);
        super::problems(ws.file(path).unwrap(), &ws)
    }

    fn lines(found: &[String]) -> Vec<&str> {
        found.iter().map(|p| p.split(": ").next().unwrap()).collect()
    }

    #[test]
    fn a_block_body_must_be_one_guarded_call() {
        let code = "fn f() {\n    let a = RcBlock::new(move || {\n        go();\n    });\n    \
                    let b = RcBlock::new(move || guarded((), || go()));\n    let c = RcBlock::new(|_: Bool| {});\n    \
                    let d = block2::RcBlock::new(move |x| {\n        ide_ui_common::util::guarded((), || go(x));\n    });\n    \
                    let e = RcBlock::new(move || {\n        risky();\n        guarded((), || go());\n    });\n    \
                    let f = StackBlock::new(|| helper(|| guarded((), go)));\n    let g = RcBlock::new(handler);\n    \
                    let h = RcBlock::new(|| -> Bool { contained(|| go()).unwrap_or(Bool::NO) });\n    \
                    let i = RcBlock::new(move || -> Bool { guarded((), || go()); Bool::YES });\n    \
                    let j = RcBlock::new(move || -> Bool { guarded((), || go()); answer() });\n}\n";
        assert_eq!(
            lines(&problems("src/a.rs", code)),
            [
                "src/a.rs:2",
                "src/a.rs:10",
                "src/a.rs:14",
                "src/a.rs:15",
                "src/a.rs:16",
                "src/a.rs:18"
            ]
        );
    }

    #[test]
    fn a_renamed_guard_counts_and_a_lookalike_does_not() {
        let code = "use ide_ui_common::util::guarded as safe;\nfn f() {\n    let a = RcBlock::new(|| safe((), go));\n    \
                    let b = RcBlock::new(|| unguarded((), go));\n}\n";
        assert_eq!(lines(&problems("src/a.rs", code)), ["src/a.rs:4"]);
    }

    #[test]
    fn a_block_in_an_appkit_class_is_read_too() {
        let code = "define_class!(\n    struct V;\n    impl V {\n        #[unsafe(method(go))]\n        fn go(&self) {\n            \
                    let b = RcBlock::new(|| run());\n        }\n    }\n);\n";
        assert_eq!(lines(&problems("src/a.rs", code)), ["src/a.rs:5", "src/a.rs:6"]);
    }

    #[test]
    fn a_method_the_runtime_calls_must_be_guarded_unless_it_only_reads() {
        let code = "define_class!(\n    struct V;\n    impl V {\n        #[unsafe(method(a))]\n        fn a(&self) {\n            \
                    go();\n        }\n        #[unsafe(method(b))]\n        fn b(&self) {\n            \
                    guarded((), || go());\n        }\n        #[unsafe(method(c))]\n        fn c(&self) -> Bool {\n            \
                    guarded((), || go());\n            Bool::YES\n        }\n        #[unsafe(method(d))]\n        \
                    fn d(&self) -> bool {\n            true\n        }\n        #[unsafe(method(e))]\n        \
                    fn e(&self) -> Bool {\n            Bool::NO\n        }\n        #[unsafe(method_id(f))]\n        \
                    fn f(&self) -> Option<Retained<NSView>> {\n            self.ivars().view.clone()\n        }\n        \
                    #[unsafe(method(g))]\n        fn g(&self) -> f64 {\n            self.ivars().width.get()\n        }\n        \
                    #[unsafe(method_id(h))]\n        fn h(&self) -> Retained<NSString> {\n            \
                    label(\"x\")\n        }\n        #[unsafe(method(i))]\n        fn i(&self) -> bool {\n            \
                    self.ivars().list.borrow().is_empty()\n        }\n        #[unsafe(method(j))]\n        fn j(&self) {}\n        \
                    fn helper(&self) {\n            go();\n        }\n        #[unsafe(method(k))]\n        fn k(&self) -> bool {\n            \
                    contained(|| go()).is_some()\n        }\n    }\n);\nimpl V {\n    fn outside(&self) {\n        go();\n    }\n}\n";
        let found = problems("src/a.rs", code);
        assert_eq!(lines(&found), ["src/a.rs:5", "src/a.rs:34", "src/a.rs:38"]);
        assert!(found[1].contains("`h`"), "{found:?}");
    }

    #[test]
    fn a_method_may_read_values_and_call_its_superclass_outside_the_guard() {
        let code = "define_class!(\n    struct V;\n    impl V {\n        #[unsafe(method(keyDown:))]\n        \
                    fn key_down(&self, event: &NSEvent) {\n            \
                    if !self.guarded(false, || handled(self, event)) {\n                \
                    let _: () = unsafe { msg_send![super(self), keyDown: event] };\n            }\n        }\n        \
                    #[unsafe(method(resignFirstResponder))]\n        fn resign(&self) -> bool {\n            \
                    let own: bool = unsafe { msg_send![super(self), resignFirstResponder] };\n            \
                    own && ide_core::main_thread::guarded(false, || ended(self))\n        }\n        \
                    #[unsafe(method(width))]\n        fn width(&self) -> f64 {\n            \
                    self.ivars().width.get() + 1.0\n        }\n        #[unsafe(method(count))]\n        \
                    fn count(&self) -> usize {\n            let n = self.guarded(0, || rows(self));\n            \
                    match n {\n                0 => 1,\n                n => n,\n            }\n        }\n        \
                    #[unsafe(method(act))]\n        fn act(&self) {\n            self.on(|| go());\n        }\n        \
                    #[unsafe(method(other))]\n        fn other(&self) {\n            self.bad();\n        }\n        \
                    fn on(&self, f: impl FnOnce()) {\n            guarded((), f);\n        }\n        \
                    fn bad(&self) {\n            go();\n        }\n    }\n);\n";
        assert_eq!(
            lines(&problems("src/a.rs", code)),
            ["src/a.rs:16", "src/a.rs:20", "src/a.rs:32"]
        );
    }

    #[test]
    fn a_helper_of_the_module_above_guards_what_it_runs_and_another_does_not() {
        let above = "mod b;\nimpl Of {\n    fn act(&self, act: impl FnOnce()) {\n        guarded((), act);\n    }\n    \
                     fn run(&self, act: impl FnOnce()) {\n        act();\n    }\n    \
                     fn own(&self, act: impl FnOnce()) {\n        guarded((), act);\n    }\n}\n";
        let code = "define_class!(\n    struct V;\n    impl V {\n        #[unsafe(method(a))]\n        fn a(&self) {\n            \
                    self.ivars().act(|| go());\n        }\n        #[unsafe(method(b))]\n        fn b(&self) {\n            \
                    self.ivars().run(|| go());\n        }\n        #[unsafe(method(c))]\n        fn c(&self) {\n            \
                    self.own(|| go());\n        }\n        fn own(&self, act: impl FnOnce()) {\n            act();\n        \
                    }\n    }\n);\n";
        let ws = snippets(&[
            ("src/main.rs", "mod a;\n"),
            ("src/a/mod.rs", above),
            ("src/a/b.rs", code),
        ]);
        let found = super::problems(ws.file("src/a/b.rs").unwrap(), &ws);
        assert_eq!(lines(&found), ["src/a/b.rs:9", "src/a/b.rs:13"]);
    }

    #[test]
    fn literal_sizes_are_found_outside_style() {
        let code = "fn f() {\n    let s = NSFont::systemFontOfSize(\n        13.0,\n    );\n    \
                    stack.setSpacing(style::space::M);\n    stack.setSpacing(4.0 as f64);\n    \
                    let m = NSFont::monospacedSystemFontOfSize_weight(12.0, w);\n}\n";
        assert_eq!(
            lines(&problems("src/a.rs", code)),
            ["src/a.rs:2", "src/a.rs:6", "src/a.rs:7"]
        );
        assert!(
            problems(
                "crates/ide-ui-common/src/style.rs",
                "fn f() { NSFont::systemFontOfSize(13.0); }"
            )
            .is_empty()
        );
    }

    #[test]
    fn literal_wrap_widths_and_starting_frames_are_found_outside_style() {
        let code = "fn f() {\n    label.setPreferredMaxLayoutWidth(200.0);\n    \
                    label.setPreferredMaxLayoutWidth(WIDTH);\n    \
                    let a = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(600.0, 400.0));\n    \
                    let b = NSSize::new(600.0, 24.0);\n}\n";
        assert_eq!(lines(&problems("src/a.rs", code)), ["src/a.rs:2", "src/a.rs:4"]);
        assert!(
            problems(
                "crates/ide-ui-common/src/style.rs",
                "const F: NSRect = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(600.0, 400.0));"
            )
            .is_empty()
        );
    }
}
