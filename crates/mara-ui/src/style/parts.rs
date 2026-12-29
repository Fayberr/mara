//! An element's property list before it is mounted.

use super::table::Setting;
use mara_reactive::{Reactive, Scope};

/// A reactive property waiting for its node: given the owning scope and a sink,
/// it creates the effect that feeds the sink.
pub(crate) type Binding = Box<dyn FnOnce(Scope, Box<dyn Fn(Setting)>)>;

/// The properties set on an element or a state style, in call order.
#[derive(Default)]
pub struct StyleParts {
    pub(crate) props: Vec<Setting>,
    /// Index into `props` of the slot each binding fills.
    pub(crate) bindings: Vec<(usize, Binding)>,
}

impl std::fmt::Debug for StyleParts {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StyleParts")
            .field("props", &self.props)
            .field("bindings", &self.bindings.len())
            .finish()
    }
}

impl StyleParts {
    pub(crate) fn push(&mut self, prop: Setting) {
        self.props.push(prop);
    }

    /// Reserves the property's place in the order, so a later static setter
    /// still wins over an earlier reactive one.
    pub(crate) fn bind<V: 'static>(
        &mut self,
        source: impl Reactive<V>,
        wrap: impl Fn(V) -> Setting + 'static,
    ) {
        let slot = self.props.len();
        self.props.push(Setting::Unset);
        self.bindings.push((
            slot,
            Box::new(move |scope: Scope, sink: Box<dyn Fn(Setting)>| {
                scope.effect(move || sink(wrap(source.get())));
            }),
        ));
    }
}
