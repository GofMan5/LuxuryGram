//! Shared reusable GPUI components for `LuxuryGram`.

pub mod tdesktop;
pub mod text_input;
pub mod tooltips;
pub mod widgets;

pub use text_input::{
    InputLineMode, InputMaskMode, LuxuryTextInput, SecretStrengthReport, assess_secret_strength,
};
pub use tooltips::{build_hover_tooltip, icon_tool_button};
pub use widgets::{
    AvatarWatchRing, ButtonVariant, PeerStatusDot, SwitchLockHint, action_pill, checkbox_control,
    flat_text_btn, format_peer_initials, glass_card, pill_badge, render_qr_matrix,
    render_toast_host, squircle_avatar, switch_control, tdesktop_section_divider,
};
