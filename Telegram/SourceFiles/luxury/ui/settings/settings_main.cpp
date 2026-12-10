// This is the source code of AyuGram for Desktop.
//
// We do not and cannot prevent the use of our code,
// but be respectful and credit the original author.
//
// Copyright @Radolyn, 2026
#include "luxury/ui/settings/settings_main.h"

#include "settings/sections/settings_main.h"
#include "lang_auto.h"
#include "luxury/plugins/plugin_manager.h"
#include "luxury/ui/luxury_logo.h"
#include "luxury/ui/settings/settings_appearance.h"
#include "luxury/ui/settings/settings_luxury.h"
#include "luxury/ui/settings/settings_chats.h"
#include "luxury/ui/settings/settings_filters.h"
#include "luxury/ui/settings/settings_funstat.h"
#include "luxury/ui/settings/settings_general.h"
#include "luxury/ui/settings/settings_other.h"
#include "luxury/ui/settings/settings_plugins.h"
#include "core/version.h"
#include "settings/settings_builder.h"
#include "settings/settings_common.h"
#include "styles/style_luxury_settings.h"
#include "styles/style_layers.h"
#include "styles/style_menu_icons.h"
#include "styles/style_settings.h"
#include "ui/painter.h"
#include "ui/widgets/buttons.h"
#include "ui/widgets/labels.h"
#include "ui/wrap/vertical_layout.h"
#include "window/window_session_controller.h"

#include <QDesktopServices>

namespace Settings {

using namespace Builder;

namespace {

void BuildLogo(SectionBuilder &builder) {
	builder.add([](const WidgetContext &ctx) -> SectionBuilder::WidgetToAdd {
		auto logo = object_ptr<Ui::RpWidget>(ctx.container);
		const auto logoRaw = logo.data();
		logoRaw->resize(
			QSize(st::settingsCloudPasswordIconSize,
				st::settingsCloudPasswordIconSize));
		logoRaw->setNaturalWidth(st::settingsCloudPasswordIconSize);
		struct LogoCache {
			qint64 source = 0;
			int ratio = 0;
			int size = 0;
			QImage image;
		};
		const auto cache = logoRaw->lifetime().make_state<LogoCache>();
		logoRaw->paintRequest(
		) | rpl::on_next([=] {
			auto p = QPainter(logoRaw);
			const auto image = LuxuryAssets::currentAppLogoPad();
			if (!image.isNull()) {
				const auto size = st::settingsCloudPasswordIconSize;
				const auto ratio = style::DevicePixelRatio();
				if (cache->source != image.cacheKey()
					|| cache->ratio != ratio
					|| cache->size != size) {
					cache->source = image.cacheKey();
					cache->ratio = ratio;
					cache->size = size;
					cache->image = image.scaled(
						size * ratio,
						size * ratio,
						Qt::KeepAspectRatio,
						Qt::SmoothTransformation);
				}
				p.drawImage(QRect(0, 0, size, size), cache->image);
			}
		}, logoRaw->lifetime());
		return { .widget = std::move(logo), .align = style::al_top };
	});
}

void BuildVersionInfo(SectionBuilder &builder) {
	builder.add([](const WidgetContext &ctx) -> SectionBuilder::WidgetToAdd {
		return {
			.widget = object_ptr<Ui::FlatLabel>(
				ctx.container,
				rpl::single(
					QString("LuxuryGram Desktop v")
					+ QString::fromLatin1(LuxuryVersionStr)),
				st::boxTitle),
			.align = style::al_top,
		};
	});

	builder.addSkip();

	builder.add([](const WidgetContext &ctx) -> SectionBuilder::WidgetToAdd {
		auto description = object_ptr<Ui::FlatLabel>(
			ctx.container,
			tr::luxury_SettingsDescription(),
			st::centeredBoxLabel);
		description->setTryMakeSimilarLines(true);
		return {
			.widget = std::move(description),
			.margin = st::boxRowPadding,
			.align = style::al_top,
		};
	});
}

void BuildCategories(SectionBuilder &builder) {
	builder.addSkip();
	builder.addDivider();
	builder.addSkip();

	builder.addSubsectionTitle(tr::luxury_CategoriesHeader());

	builder.addSectionButton({
		.title = rpl::single(QString("LuxuryGram")),
		.targetSection = LuxuryGhost::Id(),
		.icon = { &st::menuIconGroupReactions },
	});
	builder.addSectionButton({
		.title = tr::luxury_CategoryFilters(),
		.targetSection = LuxuryFilters::Id(),
		.icon = { &st::menuIconTagFilter },
	});
	builder.addSectionButton({
		.title = tr::luxury_CategoryGeneral(),
		.targetSection = LuxuryGeneral::Id(),
		.icon = { &st::menuIconShowAll },
	});
	builder.addSectionButton({
		.title = tr::luxury_CategoryAppearance(),
		.targetSection = LuxuryAppearance::Id(),
		.icon = { &st::menuIconPalette },
	});
	builder.addSectionButton({
		.title = tr::luxury_CategoryChats(),
		.targetSection = LuxuryChats::Id(),
		.icon = { &st::menuIconChatBubble },
	});
	builder.addSectionButton({
		.title = tr::luxury_CategoryOther(),
		.targetSection = LuxuryOther::Id(),
		.icon = { &st::menuIconFave },
	});
	builder.addSectionButton({
		.title = tr::luxury_FunStatTitle(),
		.targetSection = LuxuryFunStat::Id(),
		.icon = { &st::menuIconStats },
	});
	const auto plugins = builder.addSectionButton({
		.title = tr::lng_luxury_plugins_ui_title(),
		.targetSection = LuxuryPlugins::Id(),
		.icon = { &st::menuIconCustomize },
	});
	// The badge: how many plugins have an update, nothing for none.
	const auto manager = Luxury::Plugins::Manager::Maybe();
	if (plugins && manager) {
		CreateRightLabel(
			plugins,
			rpl::single(rpl::empty) | rpl::then(
				manager->changes()
			) | rpl::map([=] {
				const auto list = manager->plugins();
				const auto count = ranges::count_if(list, [](const auto &p) {
					return p.updateAvailable;
				});
				return count ? QString::number(count) : QString();
			}),
			st::settingsButton,
			tr::lng_luxury_plugins_ui_title());
	}
}

void BuildLinks(SectionBuilder &builder) {
	builder.addSkip();
	builder.addDivider();
	builder.addSkip();

	builder.addSubsectionTitle(tr::luxury_LinksHeader());

	builder.addButton({
		.id = u"luxury/repository"_q,
		.title = tr::luxury_LinksRepository(),
		.icon = { &st::menuIconChannel },
		.label = rpl::single(QString("GitHub")),
		.onClick = [=] {
			QDesktopServices::openUrl(
				QString("https://github.com/GofMan5/LuxuryGram"));
		},
	});
	builder.addButton({
		.id = u"luxury/issues"_q,
		.title = tr::luxury_LinksIssues(),
		.icon = { &st::menuIconChats },
		.onClick = [=] {
			QDesktopServices::openUrl(
				QString("https://github.com/GofMan5/LuxuryGram/issues"));
		},
	});
	builder.addButton({
		.id = u"luxury/contributing"_q,
		.title = tr::luxury_LinksContributing(),
		.icon = { &st::menuIconTranslate },
		.onClick = [=] {
			QDesktopServices::openUrl(
				QString("https://github.com/GofMan5/LuxuryGram/blob/dev/CONTRIBUTING.md"));
		},
	});
	builder.addButton({
		.id = u"luxury/documentation"_q,
		.title = tr::luxury_LinksDocumentation(),
		.icon = { &st::menuIconIpAddress },
		.onClick = [=] {
			QDesktopServices::openUrl(
				QString("https://github.com/GofMan5/LuxuryGram/tree/dev/docs"));
		},
	});

	builder.addSkip();
}

const auto kMeta = BuildHelper({
	.id = LuxuryMain::Id(),
	.parentId = MainId(),
	.title = &tr::luxury_LuxuryPreferences,
	.icon = &st::menuIconPremium,
}, [](SectionBuilder &builder) {
	BuildLogo(builder);
	builder.addSkip();
	BuildVersionInfo(builder);
	BuildCategories(builder);
	BuildLinks(builder);
});

} // namespace

rpl::producer<QString> LuxuryMain::title() {
	return tr::luxury_LuxuryPreferences();
}

LuxuryMain::LuxuryMain(
	QWidget *parent,
	not_null<Window::SessionController*> controller)
: Section(parent, controller) {
	setupContent();
}

void LuxuryMain::setupContent() {
	const auto content = Ui::CreateChild<Ui::VerticalLayout>(this);
	build(content, kMeta.build);
	Ui::ResizeFitChild(this, content);
}

} // namespace Settings
