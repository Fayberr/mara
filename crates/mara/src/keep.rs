//! State that survives a restart under `mara-dev`.
//!
//! Without the `dev` feature [`KeepExt::keep`] is `cx.signal(initial)` and none
//! of the encoding here ends up in the program.

use mara_reactive::{Scope, Signal};
use mara_types::SharedStr;

/// A value that [`cx.keep`](KeepExt::keep) can carry over a restart, as text.
///
/// Numbers, `bool`, `char`, strings, `Option`, `Vec` and tuples work already;
/// structs get it from [`keep_struct!`](crate::keep_struct). The text says what
/// shape it has, so a value whose type changed is noticed and not misread.
pub trait Keep: Sized {
    /// Appends the value to `out`.
    fn keep(&self, out: &mut String);
    /// Reads what [`keep`](Self::keep) wrote. `None` if the text has another shape.
    fn restore(input: &mut Reader<'_>) -> Option<Self>;
}

/// The text of one kept value.
///
/// ```
/// use mara::keep::{decode, encode};
/// let text = encode(&vec![(1u32, Some("a".to_string()))]);
/// assert_eq!(decode::<Vec<(u32, Option<String>)>>(&text).unwrap()[0].0, 1);
/// assert!(decode::<Vec<String>>(&text).is_none());
/// ```
pub fn encode<T: Keep>(value: &T) -> String {
    let mut out = String::new();
    value.keep(&mut out);
    out
}

/// Reads a whole value written by [`encode`].
pub fn decode<T: Keep>(text: &str) -> Option<T> {
    let mut reader = Reader {
        rest: text,
        depth: 0,
    };
    let value = T::restore(&mut reader)?;
    reader.rest.is_empty().then_some(value)
}

/// How deeply values may nest. Keeps a damaged state file from overflowing the stack.
const DEPTH: u32 = 64;

/// A position in the text of a kept value.
#[derive(Debug)]
pub struct Reader<'a> {
    rest: &'a str,
    depth: u32,
}

impl<'a> Reader<'a> {
    #[inline]
    fn eat(&mut self, c: char) -> bool {
        match self.rest.strip_prefix(c) {
            Some(rest) => {
                self.rest = rest;
                true
            }
            None => false,
        }
    }

    /// The characters up to the next separator.
    #[inline]
    fn word(&mut self) -> &'a str {
        let end = self
            .rest
            .find([',', ')', ']', '}', ':'])
            .unwrap_or(self.rest.len());
        let (word, rest) = self.rest.split_at(end);
        self.rest = rest;
        word
    }

    #[inline]
    fn text(&mut self) -> Option<String> {
        if !self.eat('"') {
            return None;
        }
        let mut out = String::new();
        let mut chars = self.rest.char_indices();
        while let Some((i, c)) = chars.next() {
            match c {
                '"' => {
                    self.rest = &self.rest[i + 1..];
                    return Some(out);
                }
                '\\' => out.push(chars.next()?.1),
                c => out.push(c),
            }
        }
        None
    }

    /// Reads `open item, item close`, calling `item` for each.
    #[inline]
    fn list(
        &mut self,
        open: char,
        close: char,
        mut item: impl FnMut(&mut Self) -> Option<()>,
    ) -> Option<()> {
        if !self.eat(open) || self.depth >= DEPTH {
            return None;
        }
        self.depth += 1;
        if !self.eat(close) {
            loop {
                item(self)?;
                if self.eat(close) {
                    break;
                }
                if !self.eat(',') {
                    return None;
                }
            }
        }
        self.depth -= 1;
        Some(())
    }

    /// Reads the `{name:value,..}` of a struct. Used by `keep_struct!`.
    #[doc(hidden)]
    #[inline]
    pub fn fields(&mut self, mut field: impl FnMut(&str, &mut Self) -> Option<()>) -> Option<()> {
        self.list('{', '}', |input| {
            let name = input.word();
            if !input.eat(':') {
                return None;
            }
            field(name, input)
        })
    }
}

#[inline]
fn write_text(text: &str, out: &mut String) {
    out.push('"');
    for c in text.chars() {
        if matches!(c, '"' | '\\') {
            out.push('\\');
        }
        out.push(c);
    }
    out.push('"');
}

/// Writes the `{name:value,..}` of a struct. Used by `keep_struct!`.
#[doc(hidden)]
#[derive(Debug)]
pub struct Fields<'a> {
    out: &'a mut String,
    first: bool,
}

impl<'a> Fields<'a> {
    #[inline]
    pub fn new(out: &'a mut String) -> Self {
        out.push('{');
        Fields { out, first: true }
    }

    #[inline]
    pub fn field<T: Keep>(&mut self, name: &str, value: &T) {
        if !self.first {
            self.out.push(',');
        }
        self.first = false;
        self.out.push_str(name);
        self.out.push(':');
        value.keep(self.out);
    }

    #[inline]
    pub fn end(self) {
        self.out.push('}');
    }
}

// `#[inline]` throughout: code for a type is only generated where it is kept,
// which without the `dev` feature is nowhere.

macro_rules! parsed {
    ($($t:ty),*) => {$(
        impl Keep for $t {
            #[inline]
            fn keep(&self, out: &mut String) {
                out.push_str(&self.to_string());
            }
            #[inline]
            fn restore(input: &mut Reader<'_>) -> Option<Self> {
                let word = input.word();
                // Rust's `parse` accepts a leading `+`, which marks `Some(...)`.
                if word.starts_with('+') {
                    return None;
                }
                word.parse().ok()
            }
        }
    )*};
}
parsed!(
    i8, i16, i32, i64, i128, isize, u8, u16, u32, u64, u128, usize, f32, f64, bool
);

impl Keep for String {
    #[inline]
    fn keep(&self, out: &mut String) {
        write_text(self, out);
    }
    #[inline]
    fn restore(input: &mut Reader<'_>) -> Option<Self> {
        input.text()
    }
}

impl Keep for SharedStr {
    #[inline]
    fn keep(&self, out: &mut String) {
        write_text(self, out);
    }
    #[inline]
    fn restore(input: &mut Reader<'_>) -> Option<Self> {
        input.text().map(SharedStr::from)
    }
}

impl Keep for char {
    #[inline]
    fn keep(&self, out: &mut String) {
        out.push('\'');
        write_text(self.encode_utf8(&mut [0; 4]), out);
    }
    #[inline]
    fn restore(input: &mut Reader<'_>) -> Option<Self> {
        if !input.eat('\'') {
            return None;
        }
        let text = input.text()?;
        let mut chars = text.chars();
        chars.next().filter(|_| chars.next().is_none())
    }
}

impl<T: Keep> Keep for Option<T> {
    #[inline]
    fn keep(&self, out: &mut String) {
        match self {
            // The mark tells an `Option<u32>` apart from a `u32`.
            Some(value) => {
                out.push('+');
                value.keep(out);
            }
            None => out.push('-'),
        }
    }
    #[inline]
    fn restore(input: &mut Reader<'_>) -> Option<Self> {
        if input.eat('+') {
            return T::restore(input).map(Some);
        }
        // A negative number also starts with `-`; `None` only ends at a delimiter.
        let none = input.rest.strip_prefix('-')?;
        if !none.is_empty() && !matches!(none.as_bytes()[0], b',' | b')' | b']' | b'}') {
            return None;
        }
        input.rest = none;
        Some(None)
    }
}

impl<T: Keep> Keep for Vec<T> {
    #[inline]
    fn keep(&self, out: &mut String) {
        out.push('[');
        for (i, item) in self.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            item.keep(out);
        }
        out.push(']');
    }
    #[inline]
    fn restore(input: &mut Reader<'_>) -> Option<Self> {
        let mut items = Vec::new();
        input.list('[', ']', |input| {
            items.push(T::restore(input)?);
            Some(())
        })?;
        Some(items)
    }
}

macro_rules! tuple {
    ($($t:ident $v:ident $i:tt),*) => {
        impl<$($t: Keep),*> Keep for ($($t,)*) {
            #[inline]
            fn keep(&self, out: &mut String) {
                out.push('(');
                $(
                    if $i > 0 {
                        out.push(',');
                    }
                    self.$i.keep(out);
                )*
                out.push(')');
            }
            #[inline]
            fn restore(input: &mut Reader<'_>) -> Option<Self> {
                if !input.eat('(') || input.depth >= DEPTH {
                    return None;
                }
                input.depth += 1;
                $(
                    if $i > 0 && !input.eat(',') {
                        return None;
                    }
                    let $v = $t::restore(input)?;
                )*
                input.depth -= 1;
                input.eat(')').then_some(($($v,)*))
            }
        }
    };
}
tuple!(A a 0);
tuple!(A a 0, B b 1);
tuple!(A a 0, B b 1, C c 2);
tuple!(A a 0, B b 1, C c 2, D d 3);
tuple!(A a 0, B b 1, C c 2, D d 3, E e 4);
tuple!(A a 0, B b 1, C c 2, D d 3, E e 4, F f 5);

/// Implements [`Keep`] for a struct, so that `cx.keep` can hold it. List every
/// field; adding, removing or renaming one later starts from the initial value.
///
/// ```
/// use mara::prelude::*;
///
/// #[derive(Clone)]
/// struct Todo { title: String, done: bool }
/// mara::keep_struct!(Todo { title, done });
///
/// fn list(cx: Scope) -> Element {
///     let todos = cx.keep("todos", Vec::<Todo>::new());
///     text_rx(move || format!("{} tasks", todos.with(Vec::len)))
/// }
/// ```
#[macro_export]
macro_rules! keep_struct {
    ($name:ident { $($field:ident),+ $(,)? }) => {
        impl $crate::Keep for $name {
            #[inline]
            fn keep(&self, out: &mut ::std::string::String) {
                let mut fields = $crate::keep::Fields::new(out);
                $(fields.field(::std::stringify!($field), &self.$field);)+
                fields.end();
            }

            #[inline]
            fn restore(input: &mut $crate::keep::Reader<'_>) -> ::std::option::Option<Self> {
                $(let mut $field = ::std::option::Option::None;)+
                input.fields(|name, input| {
                    $(if name == ::std::stringify!($field) {
                        $field = ::std::option::Option::Some($crate::Keep::restore(input)?);
                        return ::std::option::Option::Some(());
                    })+
                    ::std::option::Option::None
                })?;
                ::std::option::Option::Some($name { $($field: $field?,)+ })
            }
        }
    };
}

/// `cx.keep` on a [`Scope`].
pub trait KeepExt {
    /// A signal whose value survives restarts under `mara-dev`; without the
    /// `dev` feature it is exactly `cx.signal(initial)`.
    ///
    /// `name` identifies the value across restarts and must be unique among the
    /// signals alive at once. Items of a list need the item's id in it.
    ///
    /// ```
    /// use mara::prelude::*;
    ///
    /// fn counter(cx: Scope) -> Element {
    ///     let count = cx.keep("count", 0);
    ///     button("Add one").on_click(move || count.update(|n| *n += 1)).into_element()
    /// }
    /// ```
    fn keep<T: Keep + 'static>(self, name: &str, initial: T) -> Signal<T>;
}

impl KeepExt for Scope {
    #[inline]
    #[track_caller]
    fn keep<T: Keep + 'static>(self, name: &str, initial: T) -> Signal<T> {
        #[cfg(feature = "dev")]
        {
            crate::dev::keep(self, name, initial)
        }
        #[cfg(not(feature = "dev"))]
        {
            let _ = name;
            self.signal(initial)
        }
    }
}

#[cfg(test)]
mod tests;
