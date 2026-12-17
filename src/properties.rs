//! Dialog Properties: info berkas dan stream yang sedang diputar.

use adw::prelude::*;
use gtk::{gio, glib};

use crate::player::Player;
use crate::time::format_time;

pub fn dialog(player: &Player, file: &gio::File, has_video: bool) -> adw::PreferencesDialog {
    let page = adw::PreferencesPage::new();

    let group = adw::PreferencesGroup::builder().title("File").build();
    let info = file
        .query_info(
            "standard::display-name,standard::size",
            gio::FileQueryInfoFlags::NONE,
            gio::Cancellable::NONE,
        )
        .ok();
    let name = info
        .as_ref()
        .map(|i| i.display_name().to_string())
        .or_else(|| file.basename().map(|p| p.to_string_lossy().into_owned()))
        .unwrap_or_else(|| file.uri().to_string());
    add_row(&group, "Name", Some(name));
    add_row(
        &group,
        "Folder",
        file.parent()
            .and_then(|p| p.path())
            .map(|p| p.display().to_string()),
    );
    add_row(
        &group,
        "Size",
        info.map(|i| glib::format_size(i.size() as u64).to_string()),
    );
    add_row(&group, "Duration", player.duration().map(format_time));
    page.add(&group);

    if has_video {
        let (caps, tags) = player.video_stream();
        let s = caps.as_ref().and_then(|c| c.structure(0));
        let group = adw::PreferencesGroup::builder().title("Video").build();
        add_row(
            &group,
            "Resolution",
            s.and_then(|s| {
                Some(format!(
                    "{} × {}",
                    s.get::<i32>("width").ok()?,
                    s.get::<i32>("height").ok()?
                ))
            }),
        );
        add_row(
            &group,
            "Frame rate",
            s.and_then(|s| s.get::<gst::Fraction>("framerate").ok())
                .filter(|f| f.numer() > 0 && f.denom() > 0)
                .map(|f| format_fps(f64::from(f.numer()) / f64::from(f.denom()))),
        );
        add_row(
            &group,
            "Codec",
            tags.as_ref()
                .and_then(|t| t.get::<gst::tags::VideoCodec>().map(|v| v.get().to_owned())),
        );
        add_row(&group, "Bitrate", tags.as_ref().and_then(bitrate));
        page.add(&group);
    }

    let (caps, tags) = player.audio_stream();
    if caps.is_some() || tags.is_some() {
        let s = caps.as_ref().and_then(|c| c.structure(0));
        let group = adw::PreferencesGroup::builder().title("Audio").build();
        add_row(
            &group,
            "Codec",
            tags.as_ref()
                .and_then(|t| t.get::<gst::tags::AudioCodec>().map(|v| v.get().to_owned())),
        );
        add_row(
            &group,
            "Channels",
            s.and_then(|s| s.get::<i32>("channels").ok()).map(channels),
        );
        add_row(
            &group,
            "Sample rate",
            s.and_then(|s| s.get::<i32>("rate").ok())
                .map(|r| format!("{:.1} kHz", f64::from(r) / 1000.0)),
        );
        add_row(&group, "Bitrate", tags.as_ref().and_then(bitrate));
        page.add(&group);
    }

    let dialog = adw::PreferencesDialog::builder()
        .title("Properties")
        .search_enabled(false)
        .content_width(420)
        .build();
    dialog.add(&page);
    dialog
}

/// Baris "judul — nilai"; dilewati kalau nilainya tidak diketahui.
fn add_row(group: &adw::PreferencesGroup, title: &str, value: Option<String>) {
    let Some(value) = value.filter(|v| !v.is_empty()) else {
        return;
    };
    let row = adw::ActionRow::builder()
        .title(title)
        .subtitle(glib::markup_escape_text(&value))
        .subtitle_selectable(true)
        .css_classes(["property"])
        .build();
    group.add(&row);
}

fn bitrate(tags: &gst::TagList) -> Option<String> {
    let bits = tags
        .get::<gst::tags::Bitrate>()
        .or_else(|| tags.get::<gst::tags::NominalBitrate>())
        .map(|v| v.get())
        .filter(|b| *b > 0)?;
    Some(if bits >= 1_000_000 {
        format!("{:.1} Mb/s", f64::from(bits) / 1e6)
    } else {
        format!("{} kb/s", bits / 1000)
    })
}

fn format_fps(fps: f64) -> String {
    if (fps - fps.round()).abs() < 0.01 {
        format!("{fps:.0} fps")
    } else {
        format!("{fps:.2} fps")
    }
}

fn channels(n: i32) -> String {
    match n {
        1 => "Mono".to_owned(),
        2 => "Stereo".to_owned(),
        6 => "5.1".to_owned(),
        8 => "7.1".to_owned(),
        n => format!("{n} channels"),
    }
}
