//! The builder methods of both kinds of field.

macro_rules! common_methods {
    ($type:ident) => {
        impl $type {
            /// Lets code reach this field: type at its caret, read and move the
            /// selection, give it focus.
            pub fn handle(mut self, handle: super::TextHandle) -> Self {
                self.parts.handle = Some(handle);
                self
            }

            /// Shown in a muted color while the field is empty.
            pub fn placeholder(mut self, text: impl Into<SharedStr>) -> Self {
                self.parts.placeholder = text.into();
                self
            }

            /// The most characters the user can enter. Values set by the app
            /// are not cut.
            pub fn max_length(mut self, characters: usize) -> Self {
                self.parts.options.max_length = Some(characters);
                self
            }

            /// Marks the field as holding a bad value while true.
            pub fn invalid(self, invalid: impl Reactive<bool>) -> Self {
                *self.parts.invalid.borrow_mut() = Some(Box::new(move || invalid.get()));
                self
            }

            /// Styles the text while it is typed, such as Markdown with its signs
            /// still visible. `hook` gets one paragraph and returns byte ranges in
            /// it; objects are one [`OBJECT`](crate::OBJECT) character each. It is
            /// asked again only about paragraphs that changed, and about all of
            /// them when the theme changes. It runs during layout, so it must not
            /// write signals.
            ///
            /// ```
            /// use mara_reactive::Scope;
            /// use mara_widgets::{Span, SpanStyle, text_area};
            /// let cx = Scope::new_root();
            /// # mara_reactive::with_owner(cx, || {
            /// let draft = cx.signal(String::new());
            /// let field = text_area(draft).highlight(|paragraph| {
            ///     let loud = paragraph.starts_with('!');
            ///     let style = SpanStyle {
            ///         weight: Some(if loud { 700 } else { 400 }),
            ///         ..SpanStyle::default()
            ///     };
            ///     vec![Span { range: 0..paragraph.len(), style }]
            /// });
            /// # });
            /// ```
            pub fn highlight(
                mut self,
                hook: impl Fn(&str) -> Vec<mara_text::Span> + 'static,
            ) -> Self {
                self.parts.highlight = Some(Box::new(hook));
                self
            }

            /// The look of the text cursor: its color, width and shape, and how it
            /// blinks.
            ///
            /// ```
            /// use mara_reactive::Scope;
            /// use mara_widgets::{Caret, CaretShape, text_input};
            /// let cx = Scope::new_root();
            /// # mara_reactive::with_owner(cx, || {
            /// let command = cx.signal(String::new());
            /// let field = text_input(command)
            ///     .caret(Caret::new().shape(CaretShape::Underline).width(2.0).blink(None));
            /// # });
            /// ```
            pub fn caret(mut self, caret: crate::Caret) -> Self {
                self.parts.caret = Some(Rc::new(move || caret));
                self
            }

            /// A [`caret`](Self::caret) that follows a signal, memo or closure, such as
            /// another shape for each mode of an editor.
            pub fn caret_rx(mut self, caret: impl Reactive<crate::Caret>) -> Self {
                self.parts.caret = Some(Rc::new(move || caret.get()));
                self
            }

            /// Offers suggestions in a popup at the caret after `sign` starts a
            /// word, such as `@` for people or `:` for emoji. `provide` gets the
            /// word typed after the sign and answers with a list, or with
            /// [`Suggestions::later`](crate::Suggestions::later). Arrows move,
            /// Enter or Tab choose, Escape closes. No popup without suggestions.
            ///
            /// ```
            /// use mara_reactive::Scope;
            /// use mara_widgets::{Suggestion, text_area};
            /// let cx = Scope::new_root();
            /// # mara_reactive::with_owner(cx, || {
            /// let draft = cx.signal(String::new());
            /// let field = text_area(draft).completion('#', |query| {
            ///     ["general", "random"]
            ///         .into_iter()
            ///         .filter(|name| name.starts_with(query))
            ///         .map(|name| Suggestion::new(name).text(format!("#{name}")))
            ///         .collect::<Vec<_>>()
            /// });
            /// # });
            /// ```
            pub fn completion<R: Into<crate::Suggestions>>(
                mut self,
                sign: char,
                provide: impl Fn(&str) -> R + 'static,
            ) -> Self {
                self.parts
                    .completions
                    .push(crate::field::completion::Source {
                        sign,
                        at_start: false,
                        provide: Box::new(move |query| provide(query).into()),
                    });
                self
            }

            /// Like [`completion`](Self::completion), but only for a sign at the
            /// very start of the text, as for slash commands.
            pub fn completion_at_start<R: Into<crate::Suggestions>>(
                mut self,
                sign: char,
                provide: impl Fn(&str) -> R + 'static,
            ) -> Self {
                self.parts
                    .completions
                    .push(crate::field::completion::Source {
                        sign,
                        at_start: true,
                        provide: Box::new(move |query| provide(query).into()),
                    });
                self
            }

            /// What a suggestion's row shows, instead of its label and detail.
            pub fn suggestion_view<E: IntoElement>(
                mut self,
                view: impl Fn(&crate::Suggestion) -> E + 'static,
            ) -> Self {
                self.parts.suggestion_view =
                    Some(Rc::new(move |suggestion| view(suggestion).into_element()));
                self
            }

            /// Underlines what `checker` finds misspelled, with corrections on right
            /// click or with the menu key and Shift+F10. It runs on a thread of its
            /// own once typing rests, only on paragraphs that changed.
            ///
            /// ```
            /// use mara_reactive::Scope;
            /// use mara_widgets::text_area;
            /// let cx = Scope::new_root();
            /// # mara_reactive::with_owner(cx, || {
            /// let draft = cx.signal(String::new());
            /// let field = text_area(draft).spell_check(|paragraph: &str| {
            ///     paragraph
            ///         .match_indices("teh")
            ///         .map(|(at, word)| at..at + word.len())
            ///         .collect::<Vec<_>>()
            /// });
            /// # });
            /// ```
            pub fn spell_check(mut self, checker: impl crate::SpellCheck) -> Self {
                self.parts.spelling = Some(std::sync::Arc::new(checker));
                self
            }

            /// Runs after each change the user makes.
            pub fn on_change<R>(self, mut run: impl FnMut(&str) -> R + 'static) -> Self {
                *self.parts.on_change.borrow_mut() = Some(Box::new(move |text| {
                    run(text);
                }));
                self
            }

            /// Runs on Enter. In a text area it runs on Ctrl+Enter, or on Enter
            /// with [`TextArea::submit_on_enter`].
            pub fn on_submit<R>(self, mut run: impl FnMut(&str) -> R + 'static) -> Self {
                *self.parts.on_submit.borrow_mut() = Some(Box::new(move |text| {
                    run(text);
                }));
                self
            }
        }

        impl Styled for $type {
            fn style_parts(&mut self) -> &mut StyleParts {
                self.parts.root.style_parts()
            }
        }

        impl Interactive for $type {
            fn element_mut(&mut self) -> &mut Element {
                self.parts.root.element_mut()
            }
        }

        impl std::fmt::Debug for $type {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                // Never the value: it may be a password.
                f.debug_struct(stringify!($type))
                    .field("placeholder", &self.parts.placeholder)
                    .finish_non_exhaustive()
            }
        }
    };
}

pub(super) use common_methods;
