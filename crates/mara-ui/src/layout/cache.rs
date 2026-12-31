//! Parent dimensions that affect the layout cache.

/// A node's own dimensions and edges are the only inputs that resolve
/// against its parent. Descendants still use this node's computed dimensions
/// and the available space is kept as given.
pub(super) fn uses_parent_size(style: &taffy::Style) -> bool {
    use taffy::style::CompactLength;

    let relative = |value: CompactLength| {
        !matches!(
            value.tag(),
            CompactLength::LENGTH_TAG | CompactLength::AUTO_TAG
        )
    };
    [
        style.size.map(|v| v.into_raw()),
        style.min_size.map(|v| v.into_raw()),
        style.max_size.map(|v| v.into_raw()),
    ]
    .into_iter()
    .any(|size| relative(size.width) || relative(size.height))
        || [style.padding, style.border].into_iter().any(|edges| {
            relative(edges.left.into_raw())
                || relative(edges.right.into_raw())
                || relative(edges.top.into_raw())
                || relative(edges.bottom.into_raw())
        })
        || [style.margin, style.inset].into_iter().any(|edges| {
            relative(edges.left.into_raw())
                || relative(edges.right.into_raw())
                || relative(edges.top.into_raw())
                || relative(edges.bottom.into_raw())
        })
}

impl crate::tree::Node {
    pub fn cache_input(&self, mut input: taffy::LayoutInput) -> taffy::LayoutInput {
        if !self.uses_parent_size {
            input.parent_size = taffy::geometry::Size::NONE;
        }
        input
    }
}
