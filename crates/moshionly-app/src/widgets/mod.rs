//! The widget kit: the controls the editor is built from.
//!
//! Every widget here is a small function or builder that knows nothing about
//! documents. It takes plain values, paints itself with the tokens from
//! [`crate::theme`], and reports what the user did through its return value.

mod button;
pub mod color;
mod empty_state;
mod font_picker;
mod list_row;
mod menu;
mod modal;
pub mod numeric;
pub mod paint;
mod property_row;
mod section;
mod segmented;
mod shortcut_list;
mod slider;
mod splitter;
mod switch;
mod text_field;
mod toast;
mod tooltip;

pub use button::{ButtonKind, IconButton, TextButton, ToolButton, icon_toggle};
pub use color::{ColorField, ColorResponse, Rgba, color_picker, color_swatch};
pub use empty_state::empty_state;
pub use font_picker::{FontLists, FontPicker, FontPickerResponse, FontSamples};
pub use list_row::{ListRow, ListRowResponse, quiet_ink, row_toggle};
pub use menu::{
    Dropdown, MenuItem, context_menu, menu_at, menu_heading, menu_separator, popup_frame, submenu,
    submenu_of_width,
};
pub use modal::{ModalFrame, ModalFrameResponse, modal_footer};
pub use numeric::{NumericField, NumericResponse};
pub use property_row::{LABEL_WIDTH, control_row, pair, property_row};
pub use section::{divider, padded, section, section_header};
pub use segmented::{
    Segment, WhenNarrow, segmented, segmented_mixed, segmented_segments, segmented_segments_with,
    tabs, width_for_all_labels,
};
pub use shortcut_list::{
    DIFFERS_FROM_FIGMA, ShortcutEntry, ShortcutList, ShortcutListResponse,
    matching as matching_shortcuts,
};
pub use slider::{Slider, slider_value, slider_with_value, slider_with_value_mixed};
pub use splitter::{Grow, resized, splitter};
pub use switch::switch;
pub use text_field::{NameEdit, TextField, TextFieldResponse, name_field, search_field};
pub use toast::{Toast, ToastKind, Toasts};
pub use tooltip::tooltip;
