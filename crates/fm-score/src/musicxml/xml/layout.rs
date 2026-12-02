//! The layout list: what the lenient reading ([`super::read_lenient`]) passes over without
//! keeping it, because it says only where something is drawn or how it looks. It is in one place
//! so that it can be audited: nothing else is passed over unseen. (What says how something the
//! model knows is drawn or played, a *given*, is not here: it is read into a typed field.)
//!
//! An attribute or element is on the list only where the reading has taken no field for it: an
//! element's handler takes what it types first (`<words font-weight>`, `<credit-words justify>`),
//! and only the rest is looked up here.

/// Attributes passed over: (element, attribute), `*` for an attribute passed over on every
/// element.
pub const LAYOUT_ATTRIBUTES: &[(&str, &str)] = &[
    // positions
    ("*", "default-x"),
    ("*", "default-y"),
    ("*", "relative-x"),
    ("*", "relative-y"),
    // appearance: fonts, colour, alignment, enclosure, text decoration
    ("*", "font-family"),
    ("*", "font-style"),
    ("*", "font-size"),
    ("*", "font-weight"),
    ("*", "color"),
    ("*", "justify"),
    ("*", "halign"),
    ("*", "valign"),
    ("*", "enclosure"),
    ("*", "underline"),
    ("*", "overline"),
    ("*", "line-through"),
    ("*", "letter-spacing"),
    ("*", "line-height"),
    ("*", "dir"),
    ("*", "rotation"),
    // (a text's white space, kept as written whatever it says)
    ("*", "xml:space"),
    // the shape of curves and lines
    ("*", "bezier-x"),
    ("*", "bezier-y"),
    ("*", "bezier-x2"),
    ("*", "bezier-y2"),
    ("*", "bezier-offset"),
    ("*", "bezier-offset2"),
    ("*", "dash-length"),
    ("*", "space-length"),
    ("wedge", "spread"),
    ("bracket", "end-length"),
    ("ending", "end-length"),
    ("ending", "text-x"),
    ("ending", "text-y"),
    // a measure's width, a direction's or chord symbol's system (drawn over the top staff)
    ("measure", "width"),
    ("direction", "system"),
    ("harmony", "system"),
    // a fretboard diagram's size
    ("frame", "height"),
    ("frame", "width"),
    // sizes (a cue-sized accidental or clef)
    ("accidental", "size"),
    ("clef", "size"),
    // the staff a multi-measure rest is drawn on (anything else of a measure style is a gap)
    ("measure-style", "number"),
    // a staff hidden or resized, the spacing of a hidden one
    ("staff-details", "print-object"),
    ("staff-details", "print-spacing"),
    ("note", "print-spacing"),
    // the page: its numbering and blank pages, the spacing of staves
    ("print", "staff-spacing"),
    ("print", "page-number"),
    ("print", "blank-page"),
    // a part's name hidden (the names are drawn, not said)
    ("part-name", "print-object"),
    ("part-abbreviation", "print-object"),
];

/// Elements passed over, with everything in them: (parent, element).
pub const LAYOUT_ELEMENTS: &[(&str, &str)] = &[
    // `<print>`'s layout
    ("print", "system-layout"),
    ("print", "page-layout"),
    ("print", "staff-layout"),
    ("print", "measure-layout"),
    ("print", "measure-numbering"),
    ("print", "part-name-display"),
    ("print", "part-abbreviation-display"),
    // a multi-measure rest: a layout of whole-bar rests
    ("measure-style", "multiple-rest"),
    // a staff's size
    ("staff-details", "staff-size"),
    // the header's: its page and staff layout, the groups' brackets and the parts' names as
    // displayed (what the encoder supports is read, as the strict reading reads it)
    ("score-partwise", "defaults"),
    ("part-list", "part-group"),
    ("score-part", "part-name-display"),
    ("score-part", "part-abbreviation-display"),
];

/// Whether an attribute of an element is on the layout list.
pub(super) fn is_layout_attribute(element: &str, attribute: &str) -> bool {
    LAYOUT_ATTRIBUTES
        .iter()
        .any(|(e, a)| *a == attribute && (*e == "*" || *e == element))
}

/// Whether an element in a parent is on the layout list.
pub(super) fn is_layout_element(parent: &str, element: &str) -> bool {
    LAYOUT_ELEMENTS
        .iter()
        .any(|(p, e)| *e == element && *p == parent)
}
