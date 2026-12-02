use egui::{FontData, FontDefinitions, FontFamily};
use std::sync::Arc;

pub fn serif_family() -> FontFamily {
    FontFamily::Name("editorial_serif".into())
}

pub fn serif_italic_family() -> FontFamily {
    FontFamily::Name("editorial_serif_italic".into())
}

pub fn broad_sans_family() -> FontFamily {
    FontFamily::Name("broad_sans".into())
}

pub fn mono_family() -> FontFamily {
    FontFamily::Monospace
}

pub fn mono_medium_family() -> FontFamily {
    FontFamily::Name("editorial_mono_medium".into())
}

pub fn mono_bold_family() -> FontFamily {
    FontFamily::Name("editorial_mono_bold".into())
}

pub fn mono_italic_family() -> FontFamily {
    FontFamily::Name("editorial_mono_italic".into())
}

pub fn mono_bold_italic_family() -> FontFamily {
    FontFamily::Name("editorial_mono_bold_italic".into())
}

pub fn install_editorial_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();

    fonts.font_data.insert(
        "instrument_serif_regular".to_owned(),
        Arc::new(FontData::from_static(include_bytes!(
            "../../../assets/fonts/Instrument_Serif/InstrumentSerif-Regular.ttf"
        ))),
    );
    fonts.font_data.insert(
        "instrument_serif_italic".to_owned(),
        Arc::new(FontData::from_static(include_bytes!(
            "../../../assets/fonts/Instrument_Serif/InstrumentSerif-Italic.ttf"
        ))),
    );
    fonts.font_data.insert(
        "archivo_expanded_regular".to_owned(),
        Arc::new(FontData::from_static(include_bytes!(
            "../../../assets/fonts/Archivo/static/Archivo_Expanded-Regular.ttf"
        ))),
    );
    fonts.font_data.insert(
        "ibm_plex_mono_regular".to_owned(),
        Arc::new(FontData::from_static(include_bytes!(
            "../../../assets/fonts/IBM_Plex_Mono/IBMPlexMono-Regular.ttf"
        ))),
    );
    fonts.font_data.insert(
        "ibm_plex_mono_medium".to_owned(),
        Arc::new(FontData::from_static(include_bytes!(
            "../../../assets/fonts/IBM_Plex_Mono/IBMPlexMono-Medium.ttf"
        ))),
    );
    fonts.font_data.insert(
        "ibm_plex_mono_bold".to_owned(),
        Arc::new(FontData::from_static(include_bytes!(
            "../../../assets/fonts/IBM_Plex_Mono/IBMPlexMono-Bold.ttf"
        ))),
    );
    fonts.font_data.insert(
        "ibm_plex_mono_italic".to_owned(),
        Arc::new(FontData::from_static(include_bytes!(
            "../../../assets/fonts/IBM_Plex_Mono/IBMPlexMono-Italic.ttf"
        ))),
    );
    fonts.font_data.insert(
        "ibm_plex_mono_bold_italic".to_owned(),
        Arc::new(FontData::from_static(include_bytes!(
            "../../../assets/fonts/IBM_Plex_Mono/IBMPlexMono-BoldItalic.ttf"
        ))),
    );

    // Prepend editorial faces while preserving egui's fallback fonts for special glyphs
    if let Some(prop) = fonts.families.get_mut(&FontFamily::Proportional) {
        prop.insert(0, "archivo_expanded_regular".to_owned());
        prop.insert(0, "ibm_plex_mono_regular".to_owned());
    }
    if let Some(mono) = fonts.families.get_mut(&FontFamily::Monospace) {
        mono.insert(0, "ibm_plex_mono_regular".to_owned());
    }

    let mut fallback = vec![
        "ibm_plex_mono_regular".to_owned(),
        "archivo_expanded_regular".to_owned(),
    ];
    if let Some(default_prop) = fonts.families.get(&FontFamily::Proportional) {
        for f in default_prop {
            if !fallback.contains(f) {
                fallback.push(f.clone());
            }
        }
    }

    let mut serif_list = vec!["instrument_serif_regular".to_owned()];
    serif_list.extend(fallback.iter().cloned());
    fonts.families.insert(serif_family(), serif_list);

    let mut italic_list = vec!["instrument_serif_italic".to_owned()];
    italic_list.extend(fallback.iter().cloned());
    fonts.families.insert(serif_italic_family(), italic_list);

    let mut broad_list = vec!["archivo_expanded_regular".to_owned()];
    broad_list.extend(fallback.iter().cloned());
    fonts.families.insert(broad_sans_family(), broad_list);

    let mut mono_med_list = vec!["ibm_plex_mono_medium".to_owned()];
    mono_med_list.extend(fallback.iter().cloned());
    fonts.families.insert(mono_medium_family(), mono_med_list);

    let mut mono_bold_list = vec!["ibm_plex_mono_bold".to_owned()];
    mono_bold_list.extend(fallback.iter().cloned());
    fonts.families.insert(mono_bold_family(), mono_bold_list);

    let mut mono_italic_list = vec!["ibm_plex_mono_italic".to_owned()];
    mono_italic_list.extend(fallback.iter().cloned());
    fonts
        .families
        .insert(mono_italic_family(), mono_italic_list);

    let mut mono_bold_italic_list = vec!["ibm_plex_mono_bold_italic".to_owned()];
    mono_bold_italic_list.extend(fallback);
    fonts
        .families
        .insert(mono_bold_italic_family(), mono_bold_italic_list);

    ctx.set_fonts(fonts);
}
