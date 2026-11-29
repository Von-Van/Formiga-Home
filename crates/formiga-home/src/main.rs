//! Formiga Home: an optional dollhouse beside Formiga Desktop, where the owner steps into one
//! household's house, arranges it, shows the things the colony has found, and spends a little
//! time with the residents.

// On Windows, a window of its own and no console window behind it.
#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

mod actor;
mod app;
mod arrange;
mod art;
mod body;
mod catalog;
mod character;
mod daylight;
mod designs;
mod feelings;
mod host;
mod house;
mod household;
mod icon;
mod iso;
mod journal;
mod keepsakes;
mod life;
use formiga_art::paint;
mod path;
mod placement;
mod projects;
mod scene;
mod session;
mod show_house;
mod starter;
mod store;

use anyhow::{Context, Result, bail};
use formiga_art::Canvas;
use household::Household;
use std::path::{Path, PathBuf};

const USAGE: &str = "\
Usage: formiga-home [--sample | --formiga-home <VISIT DIRECTORY> | --from-save <FILE> [--house <N>]]
                    [--render-room <PNG> | --render-catalog <PNG> | --render-finds <PNG>
                     | --render-poses <PNG>]

  --sample                 Open Desktop's sample household: a rehearsal, kept in Home's own
                           data folder as Desktop would keep it. With no arguments at all it
                           opens too, behind a card saying that a house of your own is opened
                           from Formiga Desktop's village
  --formiga-home <DIR>     How Desktop opens a house: the visit it wrote, answered on leaving
  --from-save <FILE>       Development only: rehearse a house in a Desktop colony file, which is
                           only ever read
  --house <N>              Which house to open, counting the colony house as 0
  --render-room <PNG>      Draw the house to a PNG and exit without opening a window
  --lived-in               With --render-room, or a rehearsal with no house yet: the house a few
                           weeks on, with finds and keepsakes shown
  --floor <ID> --wall <ID> With --lived-in: the finishes to draw it in
  --render-catalog <PNG>   Draw every piece of furniture at every turn, for review
  --render-poses <PNG>     Draw everyone in every pose Home uses, for review
  --render-finds <PNG>     Draw everything the colony has, every way it can be shown, for review
  --at <SECONDS>           With --render-room: the household's own life that far in
  --rooms <N>              With --render-room or a rehearsal: the house grown to N rooms (up to 3)
  --snap <PNG>             Open the window, and after --at seconds (3 if not given) save a
                           picture of the window itself and close, for review
  --page <PAGE>            With --snap: open arranging, on finds, furniture, rooms or designs; or the
                           journal, or the project board, or a project on it opened, by its
                           id (project.hearth); or the welcome card
  --try <FILE>             With --snap: the designs page, trying the design in FILE in the house
  --theme <THEME>          With --snap: the notebook light or dark, whatever the household's
                           own preference
  --zoom <STEPS>           With --snap: the house that many whole pixels closer than fits
  --text <PERCENT>         With a rehearsal: the notebook's text that size, 100 to 150
  --hour <H> --month <M>   The house at that hour (0 to 24) and in that month (1 to 12): for a
                           picture, midday in June otherwise; for the window, the owner's clock
  --scale <N>              Pixels per scene pixel in a PNG (default 3)
  --home-version           Print the newest Home version this build reads, for packaging
  --icon <FOLDER>          Write Home's icon as .icns, .ico and .png, for packaging
";

enum Render {
    Room,
    Poses,
    Catalog,
    Finds,
}

enum Source {
    Sample,
    Visit(PathBuf),
    Save(PathBuf),
}

struct Args {
    source: Source,
    house: usize,
    render: Option<(Render, PathBuf)>,
    lived_in: bool,
    floor: String,
    wall: String,
    scale: u32,
    at: Option<f32>,
    rooms: usize,
    snap: Option<PathBuf>,
    page: Option<String>,
    try_design: Option<PathBuf>,
    theme: Option<String>,
    zoom: i32,
    hour: Option<f32>,
    month: Option<u8>,
    text: Option<u8>,
    /// Home was started with no arguments at all, as someone opening the app from Applications
    /// or the Start menu starts it, rather than by Desktop or for development: the sample house
    /// opens behind a card that says where a house of the owner's own comes from.
    welcome: bool,
}

impl Args {
    /// The hour and month asked for: for a picture, midday in June unless said otherwise, so
    /// that it is the same every time; for the window, the owner's own clock.
    fn daylight(&self, picture: bool) -> Option<daylight::Daylight> {
        if !picture && self.hour.is_none() && self.month.is_none() {
            return None;
        }
        let default = daylight::Daylight::default();
        Some(daylight::Daylight {
            hour: self.hour.unwrap_or(default.hour),
            month: self
                .month
                .and_then(|month| time::Month::try_from(month).ok())
                .unwrap_or(default.month),
        })
    }
}

/// What the packaging scripts ask of Home: the newest Home version this build reads, which goes
/// in the macOS bundle and the Windows registry for Desktop to find; or Home's icon, for the
/// bundle and the installer. Either comes first on the command line and nothing else is read, so
/// no visit or review option is ever mistaken for one.
enum Packaging {
    Version,
    Icon(PathBuf),
}

/// The packaging request `args`, the program's own name left off, begin with, if they begin with
/// one.
fn packaging_request(
    mut args: impl Iterator<Item = std::ffi::OsString>,
) -> Result<Option<Packaging>> {
    match args.next() {
        Some(first) if first == "--home-version" => Ok(Some(Packaging::Version)),
        Some(first) if first == "--icon" => Ok(Some(Packaging::Icon(
            args.next()
                .map(PathBuf::from)
                .context("--icon needs a folder to write the icon into")?,
        ))),
        _ => Ok(None),
    }
}

impl Packaging {
    /// Carry it out, and say what was done: the line Home prints before it exits.
    fn carry_out(&self) -> Result<String> {
        match self {
            Self::Version => Ok(formiga_home_contract::HOME_FORMAT_VERSION.to_string()),
            Self::Icon(folder) => {
                std::fs::create_dir_all(folder)?;
                std::fs::write(folder.join("FormigaHome.icns"), icon::icns())?;
                std::fs::write(folder.join("FormigaHome.ico"), icon::ico())?;
                std::fs::write(folder.join("FormigaHome.png"), icon::png(&icon::at(1024)))?;
                Ok(format!("Wrote Home's icon to {}", folder.display()))
            }
        }
    }
}

fn parse_args(args: impl Iterator<Item = std::ffi::OsString>) -> Result<Option<Args>> {
    let mut args = args.peekable();
    let mut parsed = Args {
        source: Source::Sample,
        house: 0,
        render: None,
        lived_in: false,
        floor: "floor.boards".to_owned(),
        wall: "wall.leafy".to_owned(),
        scale: 3,
        at: None,
        rooms: 1,
        snap: None,
        page: None,
        try_design: None,
        theme: None,
        zoom: 0,
        hour: None,
        month: None,
        text: None,
        // Desktop always says how it opens Home, and so does every development and review
        // option, so only someone opening the app itself starts it with nothing at all.
        welcome: args.peek().is_none(),
    };
    let value = |args: &mut dyn Iterator<Item = std::ffi::OsString>, flag: &str| {
        args.next()
            .map(PathBuf::from)
            .with_context(|| format!("{flag} needs a value"))
    };
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--help" | "-h") => return Ok(None),
            Some("--sample") => parsed.source = Source::Sample,
            Some(formiga_home_contract::LAUNCH_ARGUMENT) => {
                parsed.source =
                    Source::Visit(value(&mut args, formiga_home_contract::LAUNCH_ARGUMENT)?);
            }
            Some("--from-save") => parsed.source = Source::Save(value(&mut args, "--from-save")?),
            Some("--house") => {
                parsed.house = value(&mut args, "--house")?
                    .to_string_lossy()
                    .parse()
                    .context("--house is a number")?;
            }
            Some("--render-room") => {
                parsed.render = Some((Render::Room, value(&mut args, "--render-room")?));
            }
            Some("--render-catalog") => {
                parsed.render = Some((Render::Catalog, value(&mut args, "--render-catalog")?));
            }
            Some("--render-poses") => {
                parsed.render = Some((Render::Poses, value(&mut args, "--render-poses")?));
            }
            Some("--render-finds") => {
                parsed.render = Some((Render::Finds, value(&mut args, "--render-finds")?));
            }
            Some("--lived-in") => parsed.lived_in = true,
            Some("--floor") => parsed.floor = value(&mut args, "--floor")?.to_string_lossy().into(),
            Some("--wall") => parsed.wall = value(&mut args, "--wall")?.to_string_lossy().into(),
            Some("--at") => {
                parsed.at = Some(
                    value(&mut args, "--at")?
                        .to_string_lossy()
                        .parse()
                        .context("--at is a number of seconds")?,
                );
            }
            Some("--snap") => parsed.snap = Some(value(&mut args, "--snap")?),
            Some("--zoom") => {
                parsed.zoom = value(&mut args, "--zoom")?
                    .to_string_lossy()
                    .parse()
                    .context("--zoom is a number of steps")?;
            }
            Some("--theme") => {
                parsed.theme = Some(value(&mut args, "--theme")?.to_string_lossy().into());
            }
            Some("--try") => parsed.try_design = Some(value(&mut args, "--try")?),
            Some("--page") => {
                parsed.page = Some(value(&mut args, "--page")?.to_string_lossy().into());
            }
            Some("--text") => {
                parsed.text = Some(
                    value(&mut args, "--text")?
                        .to_string_lossy()
                        .parse()
                        .context("--text is a percentage, 100 to 150")?,
                );
            }
            Some("--hour") => {
                parsed.hour = Some(
                    value(&mut args, "--hour")?
                        .to_string_lossy()
                        .parse()
                        .context("--hour is a number of hours since midnight")?,
                );
            }
            Some("--month") => {
                parsed.month = Some(
                    value(&mut args, "--month")?
                        .to_string_lossy()
                        .parse()
                        .context("--month is a number, 1 for January")?,
                );
            }
            Some("--rooms") => {
                parsed.rooms = value(&mut args, "--rooms")?
                    .to_string_lossy()
                    .parse()
                    .context("--rooms is a number")?;
            }
            Some("--scale") => {
                parsed.scale = value(&mut args, "--scale")?
                    .to_string_lossy()
                    .parse()
                    .context("--scale is a number")?;
            }
            _ => bail!("unexpected argument {}\n\n{USAGE}", arg.to_string_lossy()),
        }
    }
    Ok(Some(parsed))
}

fn main() -> Result<()> {
    // Before anything else starts a thread, while the clock's offset can be read soundly.
    journal::read_local_offset();
    // For the packaging scripts, before anything else is read.
    if let Some(request) = packaging_request(std::env::args_os().skip(1))? {
        println!("{}", request.carry_out()?);
        return Ok(());
    }
    let Some(args) = parse_args(std::env::args_os().skip(1))? else {
        print!("{USAGE}");
        return Ok(());
    };
    if let Some((render, path)) = &args.render {
        let snapshot = match &args.source {
            Source::Sample => formiga_home_contract::sample::snapshot(),
            Source::Save(save) => {
                host::Colony::Save(save.clone()).open(host::Which::Nth(args.house))?
            }
            Source::Visit(_) => {
                bail!("a visit from Desktop opens a window; draw the sample or a colony file")
            }
        };
        let household = Household::new(snapshot).context("could not draw the household")?;
        let canvas = render_to(render, &household, &args);
        write_png(path, &canvas, args.scale)?;
        println!("Drew {} to {}", household.house_name(), path.display());
        return Ok(());
    }

    // One house at a time: see `store::take`. A visit that arrives while another window is open
    // is answered as busy.
    let data = store::folder();
    let open = data.as_deref().map(store::take);
    let busy = matches!(open, Some(Err(store::Busy)));
    let daylight = args.daylight(false);
    let (host, household) = match args.source {
        Source::Visit(dir) => {
            let (visit, household) = session::arrive(&dir, busy)?;
            (host::Host::Visit(visit), household)
        }
        source => {
            if busy {
                bail!("Formiga Home is already open, with a house open in it");
            }
            let (colony, label) = match source {
                Source::Save(save) => (
                    host::Colony::Save(save),
                    "Rehearsing a colony file".to_owned(),
                ),
                _ => (
                    host::Colony::Sample,
                    "Rehearsing Desktop's sample colony".to_owned(),
                ),
            };
            let mut snapshot = colony.open(host::Which::Nth(args.house))?;
            if let Some(text) = args.text {
                // For review: the notebook's text at another size than the colony's own.
                snapshot.presentation.text_scale_percent = text.clamp(100, 150);
            }
            let household =
                Household::new(snapshot.clone()).context("could not draw the household")?;
            let mut homes = store::RehearsalHomes::new(data.as_deref(), &snapshot.colony_key);
            if args.lived_in {
                // For review: a house that has been lived in, if the rehearsal has none yet.
                homes.live_in(&household, &args.floor, &args.wall);
            }
            if args.rooms > 1 {
                // For review: the rehearsal's house grown, as if the owner had built on.
                homes.grow(&snapshot, args.rooms);
            }
            (
                host::Host::Rehearsal(host::Rehearsal::new(snapshot, homes, label, colony)),
                household,
            )
        }
    };
    let open = open.and_then(Result::ok);
    let place = data.as_deref().and_then(store::WindowPlace::load);
    let text_scale = household.text_scale();
    let mut viewport = app::frameless(eframe::egui::ViewportBuilder::default())
        .with_title(format!("Formiga Home \u{2014} {}", household.house_name()))
        .with_inner_size(
            place.map_or([840.0 * text_scale, 620.0 * text_scale], |place| {
                [place.width, place.height]
            }),
        )
        // As much notebook at the smallest, whatever size its text: larger text, a larger window.
        .with_min_inner_size([640.0 * text_scale, 480.0 * text_scale])
        .with_icon({
            let picture = icon::at(64);
            eframe::egui::IconData {
                rgba: picture.rgba_bytes(),
                width: 64,
                height: 64,
            }
        });
    if let Some(place) = place {
        viewport = viewport.with_position([place.x, place.y]);
    }
    if args.snap.is_some() {
        // A window for review only: it stays behind whatever the owner is doing.
        viewport = viewport.with_active(false);
    }
    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    eframe::run_native(
        "Formiga Home",
        options,
        Box::new(move |cc| {
            let mut app = app::HomeApp::new(&cc.egui_ctx, household, host, data, open);
            if let Some(daylight) = daylight {
                app.set_daylight(daylight);
            }
            if args.welcome {
                app.welcome();
            }
            if let Some(path) = args.snap {
                app.snap(
                    path,
                    args.at.unwrap_or(3.0),
                    args.page.as_deref(),
                    args.zoom,
                );
                if let Some(file) = &args.try_design {
                    app.try_file(file);
                }
                match args.theme.as_deref() {
                    Some("dark") => cc.egui_ctx.set_theme(eframe::egui::ThemePreference::Dark),
                    Some("light") => cc.egui_ctx.set_theme(eframe::egui::ThemePreference::Light),
                    _ => {}
                }
            }
            Ok(Box::new(app))
        }),
    )
    .map_err(|error| anyhow::anyhow!("the window could not open: {error}"))
}

/// One of the review pictures.
fn render_to(render: &Render, household: &Household, args: &Args) -> Canvas {
    match render {
        Render::Catalog => art::furniture::sheet(),
        Render::Poses => show_house::poses(household),
        Render::Finds => {
            // Everything the colony has, then what a lived-in house has made of its own.
            let home = show_house::lived_in(household, &args.floor, &args.wall);
            let mut snapshot = household.snapshot.clone();
            keepsakes::stock(&mut snapshot, &home);
            let pictures = keepsakes::pictures(&home);
            art::displays::sheet(&snapshot.inventory, |item| {
                pictures
                    .get(&item.id)
                    .cloned()
                    .unwrap_or_else(|| art::displays::icon(item))
            })
        }
        Render::Room => {
            let home = if args.lived_in {
                show_house::lived_in(household, &args.floor, &args.wall)
            } else {
                starter::home(&household.snapshot)
            };
            let mut home = show_house::grown(home, args.rooms, &household.snapshot);
            arrange::settle(&mut home);
            let mut snapshot = household.snapshot.clone();
            keepsakes::stock(&mut snapshot, &home);
            let house = house::House::of(&home.rooms);
            let mut scene = scene::Scene::new(&house);
            scene.set_pictures(keepsakes::pictures(&home));
            let mut overlay = scene::Overlay {
                backdrop: true,
                daylight: args.daylight(true).unwrap_or_default(),
                ..scene::Overlay::default()
            };
            match args.at {
                // The household's own life, run forward as the window would run it.
                Some(until) => {
                    let mut life = life::Life::new(household, &house);
                    life.set_dark(overlay.daylight.dark().0);
                    life.set_hour(overlay.daylight.hour);
                    let mut now = 0.0;
                    while now < until {
                        now += 1.0 / 30.0;
                        life.tick(household, &house, &snapshot, &home.likings, now, 1.0 / 30.0);
                    }
                    for id in life.present() {
                        println!("{}", life.doing(household, &house, &snapshot, id));
                    }
                    let mut seen = house.clone();
                    let worn = life.worn();
                    seen.shown.retain(|shown| !worn.contains(&shown.item));
                    overlay.lamps_off = life.lamps_off().to_vec();
                    scene.compose(&seen, &snapshot, &mut life.actors, now, &overlay)
                }
                None => {
                    let mut actors = show_house::pose(household, &house, household.reduce_motion());
                    scene.compose(&house, &snapshot, &mut actors, 0.5, &overlay)
                }
            }
        }
    }
}

/// A canvas as a PNG, each pixel `scale` pixels square.
pub(crate) fn write_png(path: &Path, canvas: &Canvas, scale: u32) -> Result<()> {
    let scale = scale.max(1);
    let (width, height) = (canvas.width() * scale, canvas.height() * scale);
    let mut bytes = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        for x in 0..width {
            let pixel = canvas.get((x / scale) as i32, (y / scale) as i32);
            bytes.extend([pixel.r, pixel.g, pixel.b, pixel.a]);
        }
    }
    let file = std::fs::File::create(path)
        .with_context(|| format!("could not write {}", path.display()))?;
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header()?.write_image_data(&bytes)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use formiga_home_contract::sample;
    use std::ffi::OsString;

    fn parse(args: &[&str]) -> Args {
        try_parse(args).unwrap().unwrap()
    }

    fn try_parse(args: &[&str]) -> Result<Option<Args>> {
        parse_args(args.iter().map(OsString::from))
    }

    /// A scratch folder of this test's own.
    fn scratch(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("formiga-home-main-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn desktop_opens_a_visit_by_its_directory_and_every_review_flag_parses() {
        let visit = parse(&[formiga_home_contract::LAUNCH_ARGUMENT, "/visits/0e0e"]);
        assert!(matches!(&visit.source, Source::Visit(dir) if dir == Path::new("/visits/0e0e")));
        assert_eq!(visit.house, 0, "a visit is one house, which Desktop chose");
        let review = parse(&[
            "--from-save",
            "colony.json",
            "--house",
            "1",
            "--rooms",
            "3",
            "--at",
            "45",
            "--page",
            "journal",
            "--theme",
            "dark",
        ]);
        assert!(matches!(&review.source, Source::Save(file) if file == Path::new("colony.json")));
        assert_eq!((review.house, review.rooms, review.at), (1, 3, Some(45.0)));
        assert_eq!(review.page.as_deref(), Some("journal"));
        assert_eq!(review.theme.as_deref(), Some("dark"));
    }

    #[test]
    fn an_argument_home_does_not_know_is_refused_with_the_usage() {
        let refused = try_parse(&["--nonsense"])
            .err()
            .expect("an argument Home does not know is refused")
            .to_string();
        assert!(
            refused.contains("unexpected argument --nonsense"),
            "{refused}"
        );
        assert!(refused.contains(USAGE), "the usage follows the refusal");
        assert!(try_parse(&["--house"]).is_err(), "a flag without its value");
        assert!(
            try_parse(&["--house", "two"]).is_err(),
            "a house that is not a number"
        );
        assert!(
            try_parse(&["--help"]).unwrap().is_none(),
            "help prints the usage and stops"
        );
    }

    #[test]
    fn the_packaging_scripts_are_answered_only_when_their_flag_comes_first() {
        let request = |args: &[&str]| packaging_request(args.iter().map(OsString::from));
        let version = request(&["--home-version"])
            .unwrap()
            .expect("asked for first");
        assert!(matches!(version, Packaging::Version));
        assert_eq!(
            version.carry_out().unwrap(),
            formiga_home_contract::HOME_FORMAT_VERSION.to_string(),
            "what the bundle and the registry are given"
        );
        assert!(request(&[]).unwrap().is_none());
        assert!(
            request(&["--sample", "--home-version"]).unwrap().is_none(),
            "anywhere else it is an argument like any other"
        );
        assert!(
            try_parse(&["--home-version"]).is_err(),
            "and one Home does not know"
        );
        assert!(request(&["--icon"]).is_err(), "the icon needs a folder");
        let folder = scratch("icon").join("icons");
        let icon = request(&["--icon", folder.to_str().unwrap()])
            .unwrap()
            .expect("asked for first");
        let said = icon.carry_out().unwrap();
        assert!(said.ends_with(&folder.display().to_string()), "{said}");
        for name in ["FormigaHome.icns", "FormigaHome.ico", "FormigaHome.png"] {
            assert!(
                std::fs::metadata(folder.join(name)).is_ok_and(|file| file.len() > 0),
                "{name} is written for the packaging scripts"
            );
        }
        let _ = std::fs::remove_dir_all(folder.parent().unwrap());
    }

    #[test]
    fn a_colony_file_opens_each_house_as_desktops_sample_colony_does() {
        let dir = scratch("from-save");
        let file = dir.join("colony.json");
        formiga_core::SaveStore::new(file.clone())
            .save(&sample::colony())
            .unwrap();
        let colony = host::Colony::Save(file);
        for house in 0..2 {
            let opened = colony.open(host::Which::Nth(house)).unwrap();
            let mut expected = host::Colony::Sample.open(host::Which::Nth(house)).unwrap();
            // A colony file is opened now, in a visit of its own and by Home rather than by
            // Desktop's sample; everything about the household itself agrees.
            expected.session_id = opened.session_id.clone();
            expected.created_at_utc = opened.created_at_utc;
            expected.desktop_version = opened.desktop_version.clone();
            expected.days_lived = opened.days_lived;
            // Desktop's sample wears a find its scrapbook never found; read from a file, as
            // Desktop's own checks read it, nobody wears what the colony has not got.
            let never_found = |worn: &formiga_travel::TravelAccessory| match worn.item {
                formiga_travel::AccessoryItem::Pin { trinket } => opened
                    .item(&formiga_home_contract::DisplayId::find(trinket))
                    .is_none(),
                formiga_travel::AccessoryItem::Worn { .. } => false,
            };
            for traveler in expected
                .residents
                .iter_mut()
                .chain(expected.visitors.iter_mut())
            {
                if traveler.accessory.as_ref().is_some_and(never_found) {
                    traveler.accessory = None;
                }
            }
            assert_eq!(opened, expected, "house {house}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn only_home_opened_on_its_own_says_where_a_house_comes_from() {
        let opened = parse(&[]);
        assert!(opened.welcome, "opened from Applications or the Start menu");
        assert!(matches!(opened.source, Source::Sample));
        let sample = parse(&["--sample"]);
        assert!(!sample.welcome, "the sample asked for by name");
        assert!(matches!(sample.source, Source::Sample));
        let visit = parse(&[formiga_home_contract::LAUNCH_ARGUMENT, "/visits/ab"]);
        assert!(!visit.welcome, "a visit from Desktop");
        assert!(matches!(visit.source, Source::Visit(_)));
        for args in [
            &["--from-save", "colony.json"][..],
            &["--render-room", "room.png"],
            &["--snap", "window.png"],
            &["--rooms", "3"],
        ] {
            assert!(!parse(args).welcome, "{args:?}");
        }
    }
}
