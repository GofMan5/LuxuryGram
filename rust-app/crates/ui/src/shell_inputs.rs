//! Input entity constructor bundle for [`LuxuryGramShell`](crate::LuxuryGramShell).

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{AppContext as _, Context, Entity, SharedString};
use luxurygram_domain::{CoreCommand, UiSnapshot};
use luxurygram_l10n::{LangKey, Locale, lookup};

use crate::LuxuryGramShell;
use crate::bridge::UiBridge;
use crate::components::text_input::{
    InputChromeMode, InputLineMode, InputMaskMode, LuxuryTextInput,
};

pub(crate) struct ShellInputEntities {
    pub search: Entity<LuxuryTextInput>,
    pub composer: Entity<LuxuryTextInput>,
    pub palette: Entity<LuxuryTextInput>,
    pub phone_code: Entity<LuxuryTextInput>,
    pub phone: Entity<LuxuryTextInput>,
    pub otp: Entity<LuxuryTextInput>,
    pub password: Entity<LuxuryTextInput>,
    pub bot_token: Entity<LuxuryTextInput>,
    pub theme_source: Entity<LuxuryTextInput>,
    pub deleted_mark: Entity<LuxuryTextInput>,
    pub edited_mark: Entity<LuxuryTextInput>,
    pub proxy_uri: Entity<LuxuryTextInput>,
    pub funstat_filter: Entity<LuxuryTextInput>,
    pub settings_import: Entity<LuxuryTextInput>,
    pub language_search: Entity<LuxuryTextInput>,
    pub country_search: Entity<LuxuryTextInput>,
}

fn make_shell_text_input(
    id: &'static str,
    placeholder: impl Into<SharedString>,
    line_mode: InputLineMode,
    mask_mode: InputMaskMode,
    initial_text: &str,
    cx: &mut Context<'_, LuxuryGramShell>,
) -> Entity<LuxuryTextInput> {
    let placeholder = placeholder.into();
    cx.new(|cx| {
        let mut input = LuxuryTextInput::new(id, placeholder, line_mode, mask_mode, cx);
        if !initial_text.is_empty() {
            input.set_text(initial_text, cx);
        }
        input
    })
}

fn locale_placeholders(locale: Locale) -> (&'static str, &'static str, &'static str) {
    match locale {
        Locale::Ru => ("Поиск", "Сообщение...", "999 000 00 00"),
        _ => ("Search", "Write a message...", "--- --- ----"),
    }
}

pub(crate) fn create_shell_inputs(
    initial: &UiSnapshot,
    shared_bridge: &Arc<UiBridge>,
    cx: &mut Context<'_, LuxuryGramShell>,
) -> ShellInputEntities {
    let locale = Locale::from_code_or_default(&initial.control_center.settings.locale_code);
    let (search_ph, composer_ph, phone_ph) = locale_placeholders(locale);
    let search = make_shell_text_input(
        "dialogs-search-input",
        search_ph,
        InputLineMode::SingleLine,
        InputMaskMode::Plain,
        "",
        cx,
    );
    let b = Arc::clone(shared_bridge);
    search.update(cx, |input, _| {
        input.set_chrome_mode(InputChromeMode::SearchPill);
        input.set_on_change(move |query, _, _| {
            b.dispatch(CoreCommand::Search {
                query: query.to_owned(),
                scope_peer: None,
            });
        });
    });

    let shell_weak = cx.entity().downgrade();
    let composer = make_shell_text_input(
        "chat-composer-input",
        composer_ph,
        InputLineMode::MultiLine,
        InputMaskMode::Plain,
        "",
        cx,
    );
    composer.update(cx, |input, _| {
        input.set_chrome_mode(InputChromeMode::Borderless);
        let weak_submit = shell_weak.clone();
        let weak_change = shell_weak;
        let prev_has_text = Rc::new(Cell::new(false));
        let prev_has_at = Rc::new(Cell::new(false));
        input.set_on_change(move |text, _, cx| {
            let has_text = !text.trim().is_empty();
            let has_at = text.contains('@');
            if has_text != prev_has_text.get() || has_at || prev_has_at.get() {
                prev_has_text.set(has_text);
                prev_has_at.set(has_at);
                let _ = weak_change.update(cx, |_, cx| cx.notify());
            }
        });
        input.set_on_submit(move |text, window, cx| {
            let _ = weak_submit.update(cx, |shell, cx| {
                shell.submit_composer_text(text.to_owned(), window, cx);
            });
        });
    });

    create_remaining_inputs(search, composer, initial, locale, phone_ph, cx)
}

fn make_underline_input(
    id: &'static str,
    placeholder: impl Into<SharedString>,
    mask_mode: InputMaskMode,
    cx: &mut Context<'_, LuxuryGramShell>,
) -> Entity<LuxuryTextInput> {
    let entity = make_shell_text_input(
        id,
        placeholder,
        InputLineMode::SingleLine,
        mask_mode,
        "",
        cx,
    );
    entity.update(cx, |input, _| {
        input.set_chrome_mode(InputChromeMode::Underline);
    });
    entity
}

fn create_phone_inputs(
    phone_ph: &'static str,
    cx: &mut Context<'_, LuxuryGramShell>,
) -> (Entity<LuxuryTextInput>, Entity<LuxuryTextInput>) {
    let phone_code = make_shell_text_input(
        "onboarding-phone-code-input",
        "+7",
        InputLineMode::SingleLine,
        InputMaskMode::Plain,
        "+7",
        cx,
    );
    let weak_code = cx.entity().downgrade();
    phone_code.update(cx, |input, _| {
        input.set_chrome_mode(InputChromeMode::Underline);
        input.set_on_change(move |_, _, cx| {
            let _ = weak_code.update(cx, |_, cx| cx.notify());
        });
    });

    let phone = make_underline_input("onboarding-phone-input", phone_ph, InputMaskMode::Plain, cx);
    let weak_phone = cx.entity().downgrade();
    let weak_phone_sub = cx.entity().downgrade();
    phone.update(cx, |input, _| {
        input.set_on_change(move |_, _, cx| {
            let _ = weak_phone.update(cx, |_, cx| cx.notify());
        });
        input.set_on_submit(move |_, _, cx| {
            let _ = weak_phone_sub.update(cx, LuxuryGramShell::submit_active_auth_field);
        });
    });
    (phone_code, phone)
}

fn create_remaining_inputs(
    search: Entity<LuxuryTextInput>,
    composer: Entity<LuxuryTextInput>,
    initial: &UiSnapshot,
    locale: Locale,
    phone_ph: &'static str,
    cx: &mut Context<'_, LuxuryGramShell>,
) -> ShellInputEntities {
    let (phone_code, phone) = create_phone_inputs(phone_ph, cx);
    let otp = make_underline_input(
        "onboarding-otp-input",
        lookup(locale, LangKey::AuthCodePlaceholder),
        InputMaskMode::Plain,
        cx,
    );
    let password = make_underline_input(
        "onboarding-password-input",
        lookup(locale, LangKey::AuthPasswordPlaceholder),
        InputMaskMode::Password,
        cx,
    );
    let bot_token = make_underline_input(
        "onboarding-bot-token-input",
        "123456:ABC-DEF...",
        InputMaskMode::Password,
        cx,
    );

    let settings_import = make_shell_text_input(
        "cc-settings-import-input",
        "Paste exported LuxurySettings JSON...",
        InputLineMode::MultiLine,
        InputMaskMode::Plain,
        "",
        cx,
    );
    let language_search = make_picker_search_input(
        "lang-picker-search",
        lookup(locale, LangKey::TitlebarSearchPlaceholder),
        cx,
    );
    let country_search = make_picker_search_input(
        "country-picker-search",
        lookup(locale, LangKey::TitlebarSearchPlaceholder),
        cx,
    );

    ShellInputEntities {
        search,
        composer,
        palette: make_shell_text_input(
            "command-palette-input",
            lookup(locale, LangKey::CommandPalettePlaceholder),
            InputLineMode::SingleLine,
            InputMaskMode::Plain,
            "",
            cx,
        ),
        phone_code,
        phone,
        otp,
        password,
        bot_token,
        theme_source: make_shell_text_input(
            "cc-theme-source-input",
            "windowBg: #0A0B0FFF;",
            InputLineMode::MultiLine,
            InputMaskMode::Plain,
            "",
            cx,
        ),
        deleted_mark: make_shell_text_input(
            "cc-deleted-mark-input",
            "🧹",
            InputLineMode::SingleLine,
            InputMaskMode::Plain,
            &initial.control_center.settings.deleted_mark,
            cx,
        ),
        edited_mark: make_shell_text_input(
            "cc-edited-mark-input",
            "edited",
            InputLineMode::SingleLine,
            InputMaskMode::Plain,
            &initial.control_center.settings.edited_mark,
            cx,
        ),
        proxy_uri: make_shell_text_input(
            "cc-proxy-uri-input",
            "vmess://... or vless://... or socks5://host:port",
            InputLineMode::SingleLine,
            InputMaskMode::Plain,
            "",
            cx,
        ),
        funstat_filter: make_shell_text_input(
            "funstat-filter-input",
            "Filter FunStat rows...",
            InputLineMode::SingleLine,
            InputMaskMode::Plain,
            "",
            cx,
        ),
        settings_import,
        language_search,
        country_search,
    }
}

fn make_picker_search_input(
    id: &'static str,
    placeholder: impl Into<SharedString>,
    cx: &mut Context<'_, LuxuryGramShell>,
) -> Entity<LuxuryTextInput> {
    let weak = cx.entity().downgrade();
    let entity = make_shell_text_input(
        id,
        placeholder,
        InputLineMode::SingleLine,
        InputMaskMode::Plain,
        "",
        cx,
    );
    entity.update(cx, |input, _| {
        input.set_chrome_mode(InputChromeMode::SearchFlat);
        input.set_on_change(move |_, _, cx| {
            let _ = weak.update(cx, |_, cx| cx.notify());
        });
    });
    entity
}

impl LuxuryGramShell {
    pub(crate) fn sync_localized_placeholders(
        &mut self,
        locale: Locale,
        cx: &mut Context<'_, Self>,
    ) {
        if self.last_placeholder_locale == Some(locale) {
            return;
        }
        self.last_placeholder_locale = Some(locale);
        let (search_ph, composer_ph, phone_ph) = locale_placeholders(locale);
        self.search_input
            .update(cx, |input, _| input.set_placeholder(search_ph));
        self.composer_input
            .update(cx, |input, _| input.set_placeholder(composer_ph));
        self.phone_input
            .update(cx, |input, _| input.set_placeholder(phone_ph));
        self.palette_input.update(cx, |input, _| {
            input.set_placeholder(lookup(locale, LangKey::CommandPalettePlaceholder));
        });
        self.otp_input.update(cx, |input, _| {
            input.set_placeholder(lookup(locale, LangKey::AuthCodePlaceholder));
        });
        self.password_input.update(cx, |input, _| {
            input.set_placeholder(lookup(locale, LangKey::AuthPasswordPlaceholder));
        });
        self.language_search_input
            .update(cx, |input, _| input.set_placeholder(search_ph));
        self.country_search_input
            .update(cx, |input, _| input.set_placeholder(search_ph));
    }
}
