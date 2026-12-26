//! Which methods of a `define_class!` class the Objective-C runtime calls, and whether a panic in one could unwind
//! through the system's frames: whether all its body does outside `guarded(..)` and `contained(..)` is code that
//! cannot panic.

use std::collections::BTreeSet;

use syn::visit::Visit;
use syn::{BinOp, Expr, Stmt, UnOp};

use crate::source::{Cx, Source};

/// The functions and methods that catch a panic of the closure they are handed.
const GUARDS: [&str; 3] = ["guarded", "guarded_or_ask", "contained"];

/// The methods that read, set or hand on a value and cannot panic, such as `self.ivars().width.get()`; `call` and
/// `copy` are those of a block2 block, `retain`, `into_super`, `downcast_ref`, `set_ivars` and `mtm` objc2's, and
/// `cast_mut` a pointer's.
const ACCESSORS: [&str; 21] = [
    "ivars",
    "get",
    "set",
    "clone",
    "cloned",
    "copied",
    "is_some",
    "is_none",
    "unwrap_or",
    "unwrap_or_default",
    "as_ref",
    "as_deref",
    "into",
    "call",
    "copy",
    "retain",
    "into_super",
    "downcast_ref",
    "mtm",
    "cast_mut",
    "set_ivars",
];

/// The methods of `Option`, `Result` and `bool` that run the closures they are handed, which then keep to the rule.
const COMBINATORS: [&str; 10] = [
    "map",
    "map_or",
    "map_or_else",
    "unwrap_or_else",
    "or_else",
    "and_then",
    "then",
    "then_some",
    "is_some_and",
    "filter",
];

/// What a call that is allowed calls.
#[derive(Clone, Copy)]
enum Callee {
    /// A guard, or a function that runs the closures it is handed inside one.
    Guard,
    /// Anything else, which may run the closures it is handed outside a guard.
    Plain,
}

/// The macros that send a message to an Objective-C object, such as the superclass's own method, name a selector, or
/// read a constant a framework exports.
const SENDS: [&str; 4] = ["msg_send", "msg_send_id", "sel", "constant"];

/// The functions objc2 gives every class, such as `InsetFragment::alloc()`.
const OBJC2_FUNCTIONS: [&str; 2] = ["alloc", "into_super"];

/// The prefixes of the types of Apple's frameworks, whose associated functions objc2 binds.
const FRAMEWORK_TYPES: [&str; 5] = ["NS", "CG", "UI", "UN", "WK"];

/// Whether one of `attrs` is `#[unsafe(method(..))]` or `#[unsafe(method_id(..))]`, which makes a method of a
/// `define_class!` class one the Objective-C runtime calls.
pub(super) fn is_objc_method(attrs: &[syn::Attribute]) -> bool {
    attrs.iter().any(|attr| match &attr.meta {
        syn::Meta::List(list) if list.path.is_ident("unsafe") => matches!(
            list.tokens.clone().into_iter().next(),
            Some(proc_macro2::TokenTree::Ident(ident)) if ident == "method" || ident == "method_id"
        ),
        _ => false,
    })
}

/// Reads bodies for what they do outside a guard.
pub(super) struct Reader<'a, 'w> {
    cx: &'a Cx<'w>,
    /// The functions of the file and of the module above that are [`Reader::is_guarded_body`] themselves, such as a
    /// helper that runs the closure it is handed inside `guarded(..)`.
    kept: BTreeSet<Named>,
}

impl<'a, 'w> Reader<'a, 'w> {
    /// A reader of the methods in the file of `cx`, which first finds the functions there and in `above`, the module
    /// above, that keep to the rule; a function of the file hides one of the same name above.
    pub(super) fn new(cx: &'a Cx<'w>, above: Option<&Source>) -> Reader<'a, 'w> {
        let mut functions = Functions::default();
        functions.visit_file(&cx.source.syntax);
        if let Some(above) = above {
            let own: BTreeSet<Named> = functions.0.iter().map(|(name, _)| name.clone()).collect();
            let mut inherited = Functions::default();
            inherited.visit_file(&above.syntax);
            functions
                .0
                .extend(inherited.0.into_iter().filter(|(name, _)| !own.contains(name)));
        }
        let mut reader = Reader {
            cx,
            kept: BTreeSet::new(),
        };
        // A helper may call another, so the set grows until it holds still.
        loop {
            let kept: BTreeSet<Named> = functions
                .0
                .iter()
                .filter(|(_, body)| reader.is_guarded_body(body))
                .map(|(name, _)| name.clone())
                .collect();
            if kept == reader.kept {
                return reader;
            }
            reader.kept = kept;
        }
    }

    /// Whether `block` does nothing outside a guard, a call of `guarded` or `contained`, that could panic. Allowed are
    /// literals, constants, constructors, the functions of `std::ptr`, the `ACCESSORS` and, with closures that keep to
    /// the rule, the `COMBINATORS`, Objective-C messages (the `SENDS`, a camelCase method, a function of one of the
    /// `FRAMEWORK_TYPES`), helpers of the file or the module above that keep to the rule themselves, comparisons, `!`,
    /// `&&`, `||`, `let`, `if`, `return`, arrays, tuples, structs and `unsafe` blocks. Any other call, arithmetic,
    /// indexing, a loop or a `match` has to go inside the guard.
    pub(super) fn is_guarded_body(&self, block: &syn::Block) -> bool {
        block.stmts.iter().all(|stmt| self.stmt(stmt))
    }

    fn stmt(&self, stmt: &Stmt) -> bool {
        match stmt {
            Stmt::Local(local) => local.init.as_ref().is_none_or(|init| {
                self.expr(&init.expr) && init.diverge.as_ref().is_none_or(|(_, other)| self.expr(other))
            }),
            Stmt::Expr(expr, _) => self.expr(expr),
            Stmt::Macro(mac) => is_send(&mac.mac),
            Stmt::Item(_) => true,
        }
    }

    fn expr(&self, expr: &Expr) -> bool {
        match expr {
            Expr::Lit(_) | Expr::Path(_) => true,
            Expr::Call(call) => self
                .call(&call.func)
                .is_some_and(|callee| self.arguments(callee, &call.args)),
            Expr::MethodCall(call) => {
                let name = call.method.to_string();
                let callee = if GUARDS.contains(&name.as_str()) || self.kept.contains(&Named::Method(name.clone())) {
                    Some(Callee::Guard)
                } else if ACCESSORS.contains(&name.as_str())
                    || COMBINATORS.contains(&name.as_str())
                    || name.chars().any(|c| c.is_ascii_uppercase())
                {
                    Some(Callee::Plain)
                } else {
                    None
                };
                callee.is_some_and(|callee| self.expr(&call.receiver) && self.arguments(callee, &call.args))
            }
            Expr::Closure(closure) => self.expr(&closure.body),
            Expr::Macro(mac) => is_send(&mac.mac),
            Expr::Field(field) => self.expr(&field.base),
            Expr::Paren(inner) => self.expr(&inner.expr),
            Expr::Group(inner) => self.expr(&inner.expr),
            Expr::Reference(inner) => self.expr(&inner.expr),
            Expr::Cast(cast) => self.expr(&cast.expr),
            Expr::Unary(unary) => matches!(unary.op, UnOp::Not(_) | UnOp::Deref(_)) && self.expr(&unary.expr),
            Expr::Binary(binary) => {
                matches!(
                    binary.op,
                    BinOp::And(_)
                        | BinOp::Or(_)
                        | BinOp::Eq(_)
                        | BinOp::Ne(_)
                        | BinOp::Lt(_)
                        | BinOp::Le(_)
                        | BinOp::Gt(_)
                        | BinOp::Ge(_)
                ) && self.expr(&binary.left)
                    && self.expr(&binary.right)
            }
            Expr::Let(binding) => self.expr(&binding.expr),
            Expr::If(branch) => {
                self.expr(&branch.cond)
                    && self.is_guarded_body(&branch.then_branch)
                    && branch.else_branch.as_ref().is_none_or(|(_, other)| self.expr(other))
            }
            Expr::Block(block) => self.is_guarded_body(&block.block),
            Expr::Unsafe(block) => self.is_guarded_body(&block.block),
            Expr::Return(value) => value.expr.as_ref().is_none_or(|value| self.expr(value)),
            Expr::Tuple(tuple) => tuple.elems.iter().all(|elem| self.expr(elem)),
            Expr::Array(array) => array.elems.iter().all(|elem| self.expr(elem)),
            Expr::Struct(value) => {
                value.fields.iter().all(|field| self.expr(&field.expr))
                    && value.rest.as_ref().is_none_or(|rest| self.expr(rest))
            }
            _ => false,
        }
    }

    /// What `func`, the function of a call, is when it is allowed: a guard or a helper that keeps to the rule, or a
    /// constructor or a function of one of Apple's types.
    fn call(&self, func: &Expr) -> Option<Callee> {
        let Expr::Path(path) = func else {
            return None;
        };
        let resolved = self.cx.resolve(&path.path);
        let last = resolved.last()?;
        let written: Vec<String> = path.path.segments.iter().map(|s| s.ident.to_string()).collect();
        let framework = written.len() >= 2
            && written
                .get(written.len() - 2)
                .is_some_and(|ty| FRAMEWORK_TYPES.iter().any(|prefix| ty.starts_with(prefix)));
        // A bare name is never a method, but perhaps a closure the function was handed.
        let helper = written.last().is_some_and(|name| {
            self.kept.contains(&Named::Free(name.clone()))
                || written.len() > 1 && self.kept.contains(&Named::Method(name.clone()))
        });
        if GUARDS.contains(&last.as_str()) || helper {
            Some(Callee::Guard)
        } else if last.starts_with(|c: char| c.is_ascii_uppercase())
            || framework
            || OBJC2_FUNCTIONS.contains(&last.as_str())
            || matches!(resolved.as_slice(), [root, module, _, ..] if (root == "std" || root == "core") && module == "ptr")
        {
            Some(Callee::Plain)
        } else {
            None
        }
    }

    /// Whether `args` of a call of `callee` are allowed: a closure handed to a guard runs inside it, one handed to
    /// anything else must keep to the rule itself.
    fn arguments<'e>(&self, callee: Callee, args: impl IntoIterator<Item = &'e Expr>) -> bool {
        args.into_iter().all(|arg| match (callee, arg) {
            (Callee::Guard, Expr::Closure(_)) => true,
            _ => self.expr(arg),
        })
    }
}

/// Whether `func` names a guard, however it was imported.
pub(super) fn is_guard_path(cx: &Cx, func: &Expr) -> bool {
    match func {
        Expr::Path(path) => cx
            .resolve(&path.path)
            .last()
            .is_some_and(|name| GUARDS.contains(&name.as_str())),
        _ => false,
    }
}

fn is_send(mac: &syn::Macro) -> bool {
    mac.path
        .segments
        .last()
        .is_some_and(|segment| SENDS.contains(&segment.ident.to_string().as_str()))
}

/// The name of a function, and whether an `impl` holds it.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Named {
    Free(String),
    Method(String),
}

/// The functions of a file with their bodies, those inside `define_class!` too, but not the methods the runtime calls.
#[derive(Default)]
struct Functions(Vec<(Named, syn::Block)>);

impl Visit<'_> for Functions {
    fn visit_item_fn(&mut self, function: &syn::ItemFn) {
        let name = Named::Free(function.sig.ident.to_string());
        self.0.push((name, (*function.block).clone()));
        syn::visit::visit_item_fn(self, function);
    }

    fn visit_impl_item_fn(&mut self, function: &syn::ImplItemFn) {
        if !is_objc_method(&function.attrs) {
            let name = Named::Method(function.sig.ident.to_string());
            self.0.push((name, function.block.clone()));
        }
        syn::visit::visit_impl_item_fn(self, function);
    }

    fn visit_macro(&mut self, mac: &syn::Macro) {
        if mac.path.segments.last().is_some_and(|s| s.ident == "define_class")
            && let Ok(file) = syn::parse2::<syn::File>(mac.tokens.clone())
        {
            self.visit_file(&file);
        }
    }
}
