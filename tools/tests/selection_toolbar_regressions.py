"""Regression checks for issue #6 item 2 (compact icon selection toolbar)."""
from pathlib import Path
import tempfile

from library_regressions import function, source

TOP_BAR_H = 'Telegram/SourceFiles/history/view/history_view_top_bar_widget.h'
TOP_BAR_CPP = 'Telegram/SourceFiles/history/view/history_view_top_bar_widget.cpp'
INNER = 'Telegram/SourceFiles/history/history_inner_widget.cpp'
HISTORY = 'Telegram/SourceFiles/history/history_widget.cpp'
CHAT_SECTION = 'Telegram/SourceFiles/history/view/history_view_chat_section.cpp'
STYLES = 'Telegram/SourceFiles/luxury/ui/luxury_styles.style'
SETTINGS_CHATS = 'Telegram/SourceFiles/luxury/ui/settings/settings_chats.cpp'


def check(root, read=source):
    top_h = read(TOP_BAR_H)
    top_cpp = read(TOP_BAR_CPP)
    inner = read(INNER)
    history = read(HISTORY)
    chat = read(CHAT_SECTION)
    styles = read(STYLES)
    settings_chats = read(SETTINGS_CHATS)

    # Style definitions and setting toggle.
    for style_name in (
        'luxuryTopBarSelectClose:',
        'luxuryTopBarSelectForward:',
        'luxuryTopBarSelectForwardNoAuthor:',
        'luxuryTopBarSelectForwardNoCaption:',
        'luxuryTopBarSelectShot:',
        'luxuryTopBarSelectBetween:',
        'luxuryTopBarSelectSendNow:',
        'luxuryTopBarSelectDelete:',
        'luxuryTopBarSelectCountLabel:',
    ):
        assert style_name in styles, f'missing style {style_name}'

    assert 'compactSelectionToolbar' in settings_chats

    # TopBarWidget state + signals + tooltips.
    for field in (
        'bool canForwardHideAuthor = false;',
        'bool canForwardHideCaption = false;',
        'bool canSelectBetween = false;',
        'forwardHideAuthorSelectionRequest()',
        'forwardHideCaptionSelectionRequest()',
        'selectBetweenSelectionRequest()',
    ):
        assert field in top_h, f'missing in header: {field}'

    assert 'class TooltipIconButton final' in top_cpp
    assert 'Ui::Tooltip::Show(st::luxuryTooltipDelay, this);' in top_cpp

    show_sel = function(top_cpp, 'void TopBarWidget::showSelected(SelectedState state)')
    for token in (
        '_canForwardHideAuthor',
        '_canForwardHideCaption',
        '_canSelectBetween',
        'tr::luxury_CompactSelectionCount(',
    ):
        assert token in show_sel, f'showSelected missing {token}'

    vis = function(top_cpp, 'void TopBarWidget::updateControlsVisibility()')
    assert 'compactSelectionToolbar()' in vis
    for member in (
        '_compactClear',
        '_compactCount',
        '_compactForward',
        '_compactForwardNoAuthor',
        '_compactForwardNoCaption',
        '_compactMessageShot',
        '_compactSelectBetween',
        '_compactSendNow',
        '_compactDelete',
    ):
        assert member in vis, f'updateControlsVisibility missing {member}'

    # Both HistoryWidget/HistoryInner and ChatWidget wire the new actions.
    inner_state = function(inner, 'auto HistoryInner::getSelectionState() const')
    assert 'FillForwardOptionsState(' in inner_state
    assert 'result.canSelectBetween = canSelectItemsBetween();' in inner_state

    for token in (
        'forwardHideAuthorSelectionRequest(',
        'forwardHideCaptionSelectionRequest(',
        'selectBetweenSelectionRequest(',
    ):
        assert token in history, f'HistoryWidget missing {token}'
        assert token in chat, f'ChatWidget missing {token}'

    chat_state = function(chat, 'void ChatWidget::listSelectionChanged(SelectedItems &&items)')
    assert 'FillForwardOptionsState(' in chat_state
    assert 'state.canSelectBetween = _inner->canSelectItemsBetween();' in chat_state


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='luxury-select-toolbar-') as directory:
        check(Path(directory))
    print('selection_toolbar_regressions: ok')
