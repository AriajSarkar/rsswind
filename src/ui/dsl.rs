//! Ergonomic zero-proc-macro `ui!` DSL for declarative `rsswind` widget trees.
//!
//! # Example
//! ```rust
//! use rsswind::ui;
//! let tree = ui!(
//!     div("flex flex-col gap-2 p-4") {
//!         h1("Task Manager", "text-sm font-semibold"),
//!         button("Refresh", "px-3 py-1 rounded", id = "refresh", on_click = move |_| {}),
//!         input("h-8 px-2", id = "search", placeholder = "Filter..."),
//!     }
//! );
//! assert_eq!(tree.children.len(), 3);
//! ```

/// Builds declarative [`crate::ui::Node`] trees with concise JSX/SwiftUI-like syntax.
#[macro_export]
macro_rules! ui {
    // --- Containers with children block ---
    (div($classes:expr $(, $($key:ident = $val:expr),* $(,)?)?) { $($child:tt)* }) => {{
        let mut _n = $crate::tw::div($classes);
        $($(_n = $crate::__ui_attr!(_n, $key = $val);)*)?
        $crate::__ui_children!(_n; $($child)*);
        _n
    }};
    (header($classes:expr $(, $($key:ident = $val:expr),* $(,)?)?) { $($child:tt)* }) => {{
        let mut _n = $crate::tw::header($classes);
        $($(_n = $crate::__ui_attr!(_n, $key = $val);)*)?
        $crate::__ui_children!(_n; $($child)*);
        _n
    }};
    (aside($classes:expr $(, $($key:ident = $val:expr),* $(,)?)?) { $($child:tt)* }) => {{
        let mut _n = $crate::tw::aside($classes);
        $($(_n = $crate::__ui_attr!(_n, $key = $val);)*)?
        $crate::__ui_children!(_n; $($child)*);
        _n
    }};
    (nav($classes:expr $(, $($key:ident = $val:expr),* $(,)?)?) { $($child:tt)* }) => {{
        let mut _n = $crate::tw::nav($classes);
        $($(_n = $crate::__ui_attr!(_n, $key = $val);)*)?
        $crate::__ui_children!(_n; $($child)*);
        _n
    }};
    (main($classes:expr $(, $($key:ident = $val:expr),* $(,)?)?) { $($child:tt)* }) => {{
        let mut _n = $crate::tw::main($classes);
        $($(_n = $crate::__ui_attr!(_n, $key = $val);)*)?
        $crate::__ui_children!(_n; $($child)*);
        _n
    }};
    (footer($classes:expr $(, $($key:ident = $val:expr),* $(,)?)?) { $($child:tt)* }) => {{
        let mut _n = $crate::tw::footer($classes);
        $($(_n = $crate::__ui_attr!(_n, $key = $val);)*)?
        $crate::__ui_children!(_n; $($child)*);
        _n
    }};
    (scroll_view($classes:expr $(, $($key:ident = $val:expr),* $(,)?)?) { $($child:tt)* }) => {{
        let mut _n = $crate::tw::scroll_view($classes);
        $($(_n = $crate::__ui_attr!(_n, $key = $val);)*)?
        $crate::__ui_children!(_n; $($child)*);
        _n
    }};
    (button_box($classes:expr $(, $($key:ident = $val:expr),* $(,)?)?) { $($child:tt)* }) => {{
        let mut _n = $crate::tw::button_box($classes);
        $($(_n = $crate::__ui_attr!(_n, $key = $val);)*)?
        $crate::__ui_children!(_n; $($child)*);
        _n
    }};
    // --- Leaves & labeled controls ---
    (div($classes:expr $(, $($key:ident = $val:expr),* $(,)?)?)) => {{
        let mut _n = $crate::tw::div($classes);
        $($(_n = $crate::__ui_attr!(_n, $key = $val);)*)?
        _n
    }};
    (span($text:expr, $classes:expr $(, $($key:ident = $val:expr),* $(,)?)?)) => {{
        let mut _n = $crate::tw::span($text, $classes);
        $($(_n = $crate::__ui_attr!(_n, $key = $val);)*)?
        _n
    }};
    (p($text:expr, $classes:expr $(, $($key:ident = $val:expr),* $(,)?)?)) => {{
        let mut _n = $crate::tw::p($text, $classes);
        $($(_n = $crate::__ui_attr!(_n, $key = $val);)*)?
        _n
    }};
    (h1($text:expr, $classes:expr $(, $($key:ident = $val:expr),* $(,)?)?)) => {{
        let mut _n = $crate::tw::h1($text, $classes);
        $($(_n = $crate::__ui_attr!(_n, $key = $val);)*)?
        _n
    }};
    (button($label:expr, $classes:expr $(, $($key:ident = $val:expr),* $(,)?)?)) => {{
        let mut _n = $crate::tw::button($label, $classes);
        $($(_n = $crate::__ui_attr!(_n, $key = $val);)*)?
        _n
    }};
    (input($classes:expr $(, $($key:ident = $val:expr),* $(,)?)?)) => {{
        let mut _n = $crate::tw::input($classes);
        $($(_n = $crate::__ui_attr!(_n, $key = $val);)*)?
        _n
    }};
    (img($image:expr, $classes:expr $(, $($key:ident = $val:expr),* $(,)?)?)) => {{
        let mut _n = $crate::tw::img($image, $classes);
        $($(_n = $crate::__ui_attr!(_n, $key = $val);)*)?
        _n
    }};
    (icon($glyph:expr, $classes:expr $(, $($key:ident = $val:expr),* $(,)?)?)) => {{
        let mut _n = $crate::tw::icon($glyph, $classes);
        $($(_n = $crate::__ui_attr!(_n, $key = $val);)*)?
        _n
    }};
    ($expr:expr) => { $expr };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __ui_attr {
    ($n:ident, id = $v:expr) => {
        $n.id($v)
    };
    ($n:ident, node_id = $v:expr) => {
        $n.node_id($v)
    };
    ($n:ident, tag = $v:expr) => {
        $n.tag($v)
    };
    ($n:ident, style = $v:expr) => {
        $n.style_inline($v)
    };
    ($n:ident, value = $v:expr) => {
        $n.value($v)
    };
    ($n:ident, placeholder = $v:expr) => {
        $n.placeholder($v)
    };
    ($n:ident, label = $v:expr) => {
        $n.label($v)
    };
    ($n:ident, role = $v:expr) => {
        $n.role($v)
    };
    ($n:ident, tab_index = $v:expr) => {
        $n.tab_index($v)
    };
    ($n:ident, disabled = $v:expr) => {
        $n.disabled($v)
    };
    ($n:ident, checked = $v:expr) => {
        $n.checked($v)
    };
    ($n:ident, window_action = $v:expr) => {
        $n.window_action($v)
    };
    ($n:ident, virtual_rows = $v:expr) => {
        $n.virtual_rows($v)
    };
    ($n:ident, on_click = $v:expr) => {
        $n.on_click($v)
    };
    ($n:ident, on_double_click = $v:expr) => {
        $n.on_double_click($v)
    };
    ($n:ident, on_right_click = $v:expr) => {
        $n.on_right_click($v)
    };
    ($n:ident, on_scroll = $v:expr) => {
        $n.on_scroll($v)
    };
    ($n:ident, on_input = $v:expr) => {
        $n.on_input($v)
    };
    ($n:ident, on_change = $v:expr) => {
        $n.on_change($v)
    };
    ($n:ident, on_key = $v:expr) => {
        $n.on_key($v)
    };
    ($n:ident, theme = $v:expr) => {
        $n.attr("data-theme", $v)
    };
    ($n:ident, grid = $v:expr) => {
        $n.attr("data-grid", $v)
    };
}

#[doc(hidden)]
#[macro_export]
macro_rules! __ui_children {
    ($n:ident;) => {};
    ($n:ident; .. $iter:expr $(, $($rest:tt)*)?) => {
        $n = $n.children($iter);
        $($crate::__ui_children!($n; $($rest)*);)?
    };
    ($n:ident; ($expr:expr) $(, $($rest:tt)*)?) => {
        $n = $n.child($expr);
        $($crate::__ui_children!($n; $($rest)*);)?
    };
    ($n:ident; $tag:ident ( $($args:tt)* ) { $($inner:tt)* } $(, $($rest:tt)*)?) => {
        $n = $n.child($crate::ui!($tag($($args)*) { $($inner)* }));
        $($crate::__ui_children!($n; $($rest)*);)?
    };
    ($n:ident; $tag:ident ( $($args:tt)* ) $(, $($rest:tt)*)?) => {
        $n = $n.child($crate::ui!($tag($($args)*)));
        $($crate::__ui_children!($n; $($rest)*);)?
    };
}
