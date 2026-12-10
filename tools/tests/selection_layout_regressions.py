"""Regression checks for issue #5 (selection checkmark vs bubble overlap)."""
from pathlib import Path
import tempfile

from library_regressions import cpp, function, source

MESSAGE = 'Telegram/SourceFiles/history/view/history_view_message.cpp'
ELEMENT = 'Telegram/SourceFiles/history/view/history_view_element.cpp'


def check(root, read=source):
    msg_src = read(MESSAGE)
    elem_src = read(ELEMENT)

    count_geom = function(msg_src, 'QRect Message::countGeometry() const')
    resize_geom = function(msg_src, 'int Message::resizeContentGetHeight(int newWidth)')
    draw_fn = function(msg_src, 'void Message::draw(Painter &p, const PaintContext &context) const')
    add_space = function(elem_src, 'int Element::AdditionalSpaceForSelectionCheckbox(')

    assert 'FromPhotoRightReserve(rightActionSize())' in count_geom, (
        'countGeometry must reserve FromPhotoRightReserve even without rightActionSize')
    assert 'FromPhotoRightReserve(rightActionSize())' in resize_geom, (
        'resizeContentGetHeight must match countGeometry FromPhotoRightReserve')
    assert 'g.x() + g.width()' in draw_fn and 'desiredRight' in draw_fn, (
        'Wide mode checkbox placement must guard against bubble overlap')
    assert 'if (!view->hasOutLayout()' in add_space, (
        'AdditionalSpaceForSelectionCheckbox must never shift incoming hasFromPhoto onto avatar')

    # Compile and execute standalone C++ geometry verification across widths/modes.
    cpp(root, 'selection_layout_math', r'''
#include <algorithm>
#include <cassert>
#include <iostream>
#include <optional>

struct Style {
	static constexpr int msgMarginLeft = 16;
	static constexpr int msgMarginRight = 56;
	static constexpr int msgPhotoSkip = 40;
	static constexpr int msgPaddingLeft = 11;
	static constexpr int msgPaddingRight = 11;
	static constexpr int msgMaxWidth = 430;
	static constexpr int historyFastShareSize = 31;
	static constexpr int msgSelectionOffset = 30;
	static constexpr int checkSize = 20;
	static constexpr int historyScrollDeltaX = 3;
};

int FromPhotoRightReserve(std::optional<int> rightActionWidth) {
	return rightActionWidth
		? std::max(
			Style::msgPhotoSkip,
			*rightActionWidth + (Style::msgPhotoSkip - Style::historyFastShareSize))
		: Style::msgPhotoSkip;
}

int CheckPosX(int width, bool wideMode, int bubbleWidthLimit, int gRight) {
	const int desiredRight = std::max(
		bubbleWidthLimit + Style::msgPhotoSkip + Style::msgSelectionOffset + Style::msgPaddingLeft + Style::checkSize,
		gRight + Style::msgSelectionOffset + Style::msgPaddingRight);
	const int right = wideMode ? std::min(desiredRight, width) : width;
	return right
		- (Style::msgSelectionOffset - Style::checkSize) / 2
		- Style::msgPaddingRight / 2
		- Style::checkSize
		- Style::historyScrollDeltaX;
}

int main() {
	// Default mode, incoming group message WITHOUT rightActionSize (the #5 reproducer).
	for (int width : { 360, 420, 474, 520, 700, 1000 }) {
		for (int wideMult = 1; wideMult <= 4; ++wideMult) {
			const int bubbleLimit = Style::msgMaxWidth * wideMult;
			const int available = width - Style::msgMarginLeft - Style::msgMarginRight;
			int contentLeft = Style::msgMarginLeft + Style::msgPhotoSkip;
			int contentWidth = std::max(available - FromPhotoRightReserve(std::nullopt), 0);
			contentWidth = std::min(contentWidth, bubbleLimit);
			const int contentRight = contentLeft + contentWidth;
			const int checkX = CheckPosX(width, false, bubbleLimit, contentRight);
			assert(contentRight <= width - Style::msgMarginRight);
			assert(contentRight <= checkX);
		}
	}

	// Default mode, incoming group message WITH fast-share button (31px) or wide comments button (54px).
	for (int rightW : { 31, 54 }) {
		const int width = 474;
		const int available = width - Style::msgMarginLeft - Style::msgMarginRight;
		const int contentLeft = Style::msgMarginLeft + Style::msgPhotoSkip;
		const int contentWidth = std::max(available - FromPhotoRightReserve(rightW), 0);
		const int contentRight = contentLeft + contentWidth;
		const int checkX = CheckPosX(width, false, Style::msgMaxWidth, contentRight);
		assert(contentRight <= checkX);
	}

	// Wide mode with large wideMultiplier must still keep checkbox right of bubble.
	for (int width : { 780, 960, 1280 }) {
		for (int wideMult = 1; wideMult <= 4; ++wideMult) {
			const int bubbleLimit = Style::msgMaxWidth * wideMult;
			const int available = width - Style::msgMarginLeft - Style::msgMarginRight;
			const int contentLeft = Style::msgMarginLeft + Style::msgPhotoSkip;
			int contentWidth = std::max(available - FromPhotoRightReserve(std::nullopt), 0);
			contentWidth = std::min(contentWidth, bubbleLimit);
			const int contentRight = contentLeft + contentWidth;
			const int checkX = CheckPosX(width, true, bubbleLimit, contentRight);
			assert(contentRight < checkX);
		}
	}

	std::cout << "selection_layout_regressions: math ok\n";
	return 0;
}
''')


if __name__ == '__main__':
    with tempfile.TemporaryDirectory(prefix='luxury-selection-layout-') as directory:
        check(Path(directory))
    print('selection_layout_regressions: ok')
