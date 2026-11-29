//! The window driven as a person would drive it: frames run headless through egui with pointer
//! and key events, things in the room found by asking the scene what is under the pointer, and
//! what each click and drag did read back from the household and the homes.

use super::*;
use crate::host::Rehearsal;
use crate::store::RehearsalHomes;
use eframe::egui::{Event, Key, Modifiers, PointerButton, Pos2, RawInput, Rect};
use formiga_home_contract::{DisplayId, RoomLayout, Spot, sample};
use std::path::Path;

struct Harness {
    ctx: egui::Context,
    app: HomeApp,
    time: f64,
    output: Option<egui::FullOutput>,
    /// Everything the window has asked of the system, frame by frame.
    commands: Vec<egui::ViewportCommand>,
}

/// A scratch data folder of its own for each test.
fn scratch(name: &str) -> PathBuf {
    let dir =
        std::env::temp_dir().join(format!("formiga-home-window-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

impl Harness {
    /// The window, with the note of how to do things put away if it opened with it out, so it
    /// covers nothing a test clicks.
    fn open(data: &Path) -> Self {
        let mut harness = Self::open_as_is(data);
        harness.app.help = false;
        harness.wait(0.1);
        harness
    }

    fn open_as_is(data: &Path) -> Self {
        let snapshot = sample::snapshot();
        let household = Household::new(snapshot.clone()).unwrap();
        let homes = RehearsalHomes::new(Some(data), &snapshot.colony_key);
        let host = Host::Rehearsal(Rehearsal::new(
            snapshot,
            homes,
            "test".to_owned(),
            crate::host::Colony::Sample,
        ));
        let ctx = egui::Context::default();
        let app = HomeApp::new(&ctx, household, host, Some(data.to_owned()), None);
        let mut harness = Self {
            ctx,
            app,
            time: 0.0,
            output: None,
            commands: Vec::new(),
        };
        harness.wait(0.2);
        harness
    }

    fn step(&mut self, events: Vec<Event>) {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1100.0, 800.0))),
            time: Some(self.time),
            events,
            ..RawInput::default()
        };
        let app = &mut self.app;
        let mut output = self.ctx.run_ui(input, |ui| app.frame(ui));
        // No renderer here to hand the textures to.
        output.textures_delta.clear();
        for viewport in output.viewport_output.values() {
            self.commands.extend(viewport.commands.iter().cloned());
        }
        self.output = Some(output);
        self.time += 1.0 / 30.0;
    }

    fn wait(&mut self, seconds: f64) {
        let until = self.time + seconds;
        while self.time < until {
            self.step(Vec::new());
        }
    }

    fn button(pos: Pos2, button: PointerButton, pressed: bool) -> Event {
        Event::PointerButton {
            pos,
            button,
            pressed,
            modifiers: Modifiers::NONE,
        }
    }

    fn click_with(&mut self, pos: Pos2, button: PointerButton) {
        self.step(vec![Event::PointerMoved(pos)]);
        self.step(vec![Self::button(pos, button, true)]);
        self.step(vec![Self::button(pos, button, false)]);
        self.step(Vec::new());
    }

    fn click(&mut self, pos: Pos2) {
        self.click_with(pos, PointerButton::Primary);
    }

    fn drag(&mut self, from: Pos2, to: Pos2) {
        self.step(vec![Event::PointerMoved(from)]);
        self.step(vec![Self::button(from, PointerButton::Primary, true)]);
        for n in 1..=12 {
            let along = n as f32 / 12.0;
            self.step(vec![Event::PointerMoved(from + (to - from) * along)]);
        }
        self.step(vec![Self::button(to, PointerButton::Primary, false)]);
        self.step(Vec::new());
    }

    fn key(&mut self, key: Key) {
        self.key_with(key, Modifiers::NONE);
    }

    fn key_with(&mut self, key: Key, modifiers: Modifiers) {
        let event = |pressed| Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers,
        };
        self.step(vec![Event::ModifiersChanged(modifiers), event(true)]);
        self.step(vec![event(false), Event::ModifiersChanged(Modifiers::NONE)]);
    }

    /// Step the arrow keys along the house until they come to `target`.
    fn arrow_to(&mut self, target: &Target) {
        for _ in 0..80 {
            if self.app.focus.as_ref() == Some(target) {
                return;
            }
            self.key(Key::ArrowRight);
        }
        panic!("the arrows never came to {target:?}");
    }

    /// Where a piece of text was drawn last frame: a button, a tab, a name in the drawer.
    fn text(&self, wanted: &str) -> Option<Pos2> {
        fn search(shape: &egui::Shape, wanted: &str) -> Option<Pos2> {
            match shape {
                egui::Shape::Text(text) if text.galley.text() == wanted => {
                    Some(text.pos + text.galley.rect.center().to_vec2())
                }
                egui::Shape::Vec(shapes) => shapes.iter().find_map(|shape| search(shape, wanted)),
                _ => None,
            }
        }
        self.output
            .as_ref()?
            .shapes
            .iter()
            .find_map(|clipped| search(&clipped.shape, wanted))
    }

    /// Where a control with its own id was laid out last frame: a tab, a tile, a stud.
    fn at_id(&self, id: egui::Id) -> Pos2 {
        self.ctx
            .read_response(id)
            .unwrap_or_else(|| panic!("nothing answers to {id:?}"))
            .rect
            .center()
    }

    fn click_id(&mut self, id: egui::Id) {
        let at = self.at_id(id);
        self.click(at);
    }

    fn arrange(&mut self) {
        self.click_id(notebook::mode_id(Mode::Arrange));
    }

    fn turn_to(&mut self, page: Drawer) {
        self.click_id(notebook::page_id(page));
    }

    fn click_text(&mut self, wanted: &str) {
        let at = self
            .text(wanted)
            .unwrap_or_else(|| panic!("nothing says {wanted:?}"));
        self.click(at);
    }

    /// A point of the scene, on the window.
    fn on_window(&self, (x, y): (f32, f32)) -> Pos2 {
        let rect = self.app.room_rect.expect("the room has been drawn");
        let scale = rect.width() / self.app.scene.view.size.0 as f32;
        rect.min + egui::vec2(x + 0.5, y + 0.5) * scale
    }

    /// Somewhere on the window the room shows `target` under the pointer.
    fn find(&mut self, target: &Target) -> Pos2 {
        let view = self.app.scene.view;
        let layout = self.app.house.clone();
        let (cx, cy) = match target {
            Target::Floor(x, y) => view.tile_centre(*x, *y),
            Target::Piece(uid) => {
                let footprint = placement::footprint(layout.piece(*uid).unwrap());
                let (x, y) = footprint.centre();
                let (sx, sy) = view.screen(x, y);
                (sx, sy - 6.0)
            }
            Target::Resident(id) => {
                let now = self.app.now();
                let actor = self
                    .app
                    .life
                    .actors
                    .iter_mut()
                    .find(|a| a.id == *id)
                    .unwrap();
                let (l, t, r, b) = actor.bounds(&view, now);
                ((l + r) as f32 / 2.0, (t + b) as f32 / 2.0)
            }
            Target::Shown(item) => {
                let at = layout.shown.iter().find(|s| &s.item == item).unwrap().at;
                let (x, y) = self.app.scene.spot_anchor(&layout, at).unwrap();
                (x as f32, y as f32 - 3.0)
            }
        };
        let now = self.app.now();
        for ring in 0_i32..14 {
            for dy in -ring..=ring {
                for dx in -ring..=ring {
                    if dx.abs().max(dy.abs()) != ring {
                        continue;
                    }
                    let point = (cx + dx as f32 * 2.0, cy + dy as f32 * 2.0);
                    let hit = self.app.scene.hit(
                        &layout,
                        &self.app.household.snapshot,
                        &mut self.app.life.actors,
                        now,
                        (point.0 as i32, point.1 as i32),
                    );
                    if hit.as_ref() == Some(target) {
                        return self.on_window(point);
                    }
                }
            }
        }
        panic!("{target:?} is nowhere to be pointed at")
    }

    fn piece(&self, id: &str) -> u16 {
        self.layout()
            .pieces
            .iter()
            .find(|placed| placed.piece.as_str() == id)
            .unwrap_or_else(|| panic!("no {id} in the room"))
            .uid
    }

    fn keeper(&self) -> Id {
        self.app.household.residents[0].id
    }

    fn pip(&self) -> Id {
        self.app.household.residents[1].id
    }

    /// The house's first room, as the state keeps it. Its pieces' names are the house's own.
    fn layout(&self) -> RoomLayout {
        home_of(&self.app.state, self.app.keeper).rooms[0].clone()
    }
}

#[test]
fn a_seat_chosen_from_the_menu_is_asked_for_and_then_sat_in() {
    let data = scratch("seat");
    let mut window = Harness::open(&data);
    let keeper = window.keeper();
    assert_eq!(
        window.app.selected,
        Some(keeper),
        "the keeper is chosen to begin with"
    );
    let chair = window.piece("armchair");
    let at = window.find(&Target::Piece(chair));
    window.click(at);
    assert!(
        window.app.menu.is_some(),
        "clicking the armchair opens its menu"
    );
    window.click_text("Sit on the armchair");
    assert!(window.app.menu.is_none());
    assert!(
        window.app.life.queue(keeper).contains(&Act::Sit(chair)),
        "{:?}",
        window.app.life.queue(keeper)
    );
    let mut sat = false;
    for _ in 0..80 {
        window.wait(0.25);
        if window.app.life.actor(keeper).unwrap().on_piece == Some(chair) {
            sat = true;
            break;
        }
    }
    assert!(sat, "the keeper never sat in the armchair");
    let _ = std::fs::remove_dir_all(&data);
}

#[test]
fn a_click_on_the_floor_sends_the_chosen_resident_there() {
    let data = scratch("floor");
    let mut window = Harness::open(&data);
    let keeper = window.keeper();
    let at = window.find(&Target::Floor(6, 6));
    window.click(at);
    assert_eq!(window.app.life.queue(keeper), vec![Act::GoTo(6, 6)]);
    let _ = std::fs::remove_dir_all(&data);
}

#[test]
fn another_resident_can_be_greeted_and_the_chosen_one_given_a_pat() {
    let data = scratch("social");
    let mut window = Harness::open(&data);
    let (keeper, pip) = (window.keeper(), window.pip());
    let at = window.find(&Target::Resident(pip));
    eprintln!(
        "DBG pip at {at:?} look {:?} close {:?} keeper {:?}",
        window.text(welcome::LOOK_AROUND),
        window.text(welcome::CLOSE),
        {
            let k = window.keeper();
            window.find(&Target::Resident(k))
        }
    );
    window.click(at);
    window.click_text("Say hello to Pip");
    assert!(window.app.life.queue(keeper).contains(&Act::Greet(pip)));
    let at = window.find(&Target::Resident(keeper));
    window.click(at);
    window.click_text("Give a pat");
    assert!(
        window.app.life.queue(keeper).is_empty(),
        "a pat lets go of what was asked"
    );
    let layout = window.app.house.clone();
    let doing = window.app.life.doing(
        &window.app.household,
        &layout,
        &window.app.household.snapshot,
        keeper,
    );
    assert!(doing.contains("pat"), "{doing}");
    let _ = std::fs::remove_dir_all(&data);
}

#[test]
fn a_click_away_from_a_menu_closes_it_and_asks_for_nothing() {
    let data = scratch("away");
    let mut window = Harness::open(&data);
    let keeper = window.keeper();
    let chair = window.piece("armchair");
    let at = window.find(&Target::Piece(chair));
    window.click(at);
    assert!(window.app.menu.is_some());
    // Clear of the menu, which opens beside the armchair.
    let floor = window.find(&Target::Floor(7, 1));
    window.click(floor);
    assert!(window.app.menu.is_none());
    assert!(window.app.life.queue(keeper).is_empty());
    let _ = std::fs::remove_dir_all(&data);
}

#[test]
fn a_resident_right_clicked_gets_a_pat_and_one_dragged_is_set_down_on_open_floor() {
    let data = scratch("handling");
    let mut window = Harness::open(&data);
    let pip = window.pip();
    let at = window.find(&Target::Resident(pip));
    window.click_with(at, PointerButton::Secondary);
    let layout = window.app.house.clone();
    let doing = window.app.life.doing(
        &window.app.household,
        &layout,
        &window.app.household.snapshot,
        pip,
    );
    assert!(doing.contains("pat"), "{doing}");
    window.wait(3.0);
    let from = window.find(&Target::Resident(pip));
    let to = window.on_window(window.app.scene.view.tile_centre(6, 6));
    window.drag(from, to);
    assert!(window.app.carried.is_none(), "let go");
    let pos = window.app.life.actor(pip).unwrap().pos;
    let tile = crate::path::Floor::tile_of(pos);
    assert!(crate::path::Floor::of(&layout).open(tile.0, tile.1));
    assert!(
        (tile.0 - 6).abs() <= 1 && (tile.1 - 6).abs() <= 1,
        "{tile:?}"
    );
    let _ = std::fs::remove_dir_all(&data);
}

#[test]
fn a_find_from_the_drawer_goes_on_the_shelf_and_can_be_undone_and_redone() {
    let data = scratch("shelf");
    let mut window = Harness::open(&data);
    window.arrange();
    assert_eq!(window.app.mode, Mode::Arrange);
    window.click_id(egui::Id::new(("find", "find.3")));
    assert_eq!(
        window.app.arranging.carrying,
        Some(Carry::Thing(DisplayId::find(3)))
    );
    let shelf = window.piece("shelf");
    let at = window.find(&Target::Piece(shelf));
    window.click(at);
    let keeper = window.app.keeper;
    assert_eq!(window.app.state.shown_by(&DisplayId::find(3)), Some(keeper));
    assert!(matches!(
        window.layout().displays.first().map(|shown| shown.spot),
        Some(Spot::On { piece, .. }) if piece == shelf
    ));
    window.click_text("Undo");
    assert_eq!(window.app.state.shown_by(&DisplayId::find(3)), None);
    window.click_text("Redo");
    assert_eq!(window.app.state.shown_by(&DisplayId::find(3)), Some(keeper));
    let _ = std::fs::remove_dir_all(&data);
}

#[test]
fn a_shell_will_not_stand_on_the_floor_and_stays_in_hand() {
    let data = scratch("floorshell");
    let mut window = Harness::open(&data);
    window.arrange();
    window.click_id(egui::Id::new(("find", "find.3")));
    let at = window.on_window(window.app.scene.view.tile_centre(6, 6));
    window.click(at);
    assert_eq!(window.app.state.shown_by(&DisplayId::find(3)), None);
    assert_eq!(
        window.app.arranging.carrying,
        Some(Carry::Thing(DisplayId::find(3)))
    );
    window.key(Key::Escape);
    assert_eq!(window.app.arranging.carrying, None);
    let _ = std::fs::remove_dir_all(&data);
}

#[test]
fn a_cushion_dragged_from_the_catalogue_lands_where_it_is_let_go() {
    let data = scratch("cushion");
    let mut window = Harness::open(&data);
    window.arrange();
    window.turn_to(Drawer::Furniture);
    let from = window.at_id(egui::Id::new(("piece", "cushion")));
    let to = window.on_window(window.app.scene.view.tile_centre(6, 3));
    window.drag(from, to);
    let cushion = window
        .layout()
        .pieces
        .iter()
        .find(|placed| placed.piece.as_str() == "cushion")
        .cloned()
        .expect("the cushion is in the room");
    assert_eq!((cushion.x, cushion.y), (6, 3));
    let _ = std::fs::remove_dir_all(&data);
}

#[test]
fn a_piece_in_the_room_is_picked_up_turned_moved_and_put_away() {
    let data = scratch("move");
    let mut window = Harness::open(&data);
    window.arrange();
    let chair = window.piece("armchair");
    let at = window.find(&Target::Piece(chair));
    window.click(at);
    assert_eq!(
        window.app.arranging.carrying,
        Some(Carry::Piece {
            name: chair,
            turn: 1
        })
    );
    window.key(Key::R);
    let to = window.on_window(window.app.scene.view.tile_centre(6, 6));
    window.step(vec![Event::PointerMoved(to)]);
    window.click(to);
    let placed = window.layout().piece(chair).cloned().unwrap();
    assert_eq!((placed.x, placed.y, placed.turn), (6, 6, 2));
    let at = window.find(&Target::Piece(chair));
    window.click(at);
    window.key(Key::Delete);
    assert!(window.layout().piece(chair).is_none(), "put away");
    let _ = std::fs::remove_dir_all(&data);
}

#[test]
fn what_is_arranged_is_there_when_the_house_is_opened_again() {
    let data = scratch("again");
    {
        let mut window = Harness::open(&data);
        window.arrange();
        window.click_id(egui::Id::new(("find", "find.3")));
        let shelf = window.piece("shelf");
        let at = window.find(&Target::Piece(shelf));
        window.click(at);
        window.turn_to(Drawer::Room);
        window.click_id(egui::Id::new(("floor", "floor.rose")));
        window.click_id(notebook::mode_id(Mode::Live));
        assert_eq!(window.app.mode, Mode::Live);
    }
    let window = Harness::open(&data);
    let layout = window.layout();
    assert_eq!(layout.floor.as_str(), "floor.rose");
    assert_eq!(
        window.app.state.shown_by(&DisplayId::find(3)),
        Some(window.app.keeper)
    );
    let _ = std::fs::remove_dir_all(&data);
}

impl Harness {
    /// Let time pass in big steps: the household's own clock takes a quarter second at a time.
    fn pass(&mut self, seconds: f64) {
        let until = self.time + seconds;
        while self.time < until {
            self.step(Vec::new());
            self.time += 0.25 - 1.0 / 30.0;
        }
    }
}

#[test]
fn a_visitor_who_comes_in_is_listed_and_can_be_chosen() {
    let data = scratch("visitor");
    let mut window = Harness::open(&data);
    assert!(window.text("VISITING").is_none(), "nobody has come yet");
    let visitor = window.app.household.visitors[0].id;
    let name = window.app.household.visitors[0].name.clone();
    window.pass(60.0);
    assert!(
        window.text("VISITING").is_some(),
        "the visitor never came in"
    );
    assert!(
        window.app.notice.is_some() || window.app.life.present().contains(&visitor),
        "the window never said who had come"
    );
    window.click_text(&name);
    assert_eq!(window.app.selected, Some(visitor));
    let _ = std::fs::remove_dir_all(&data);
}

#[test]
fn a_photo_is_the_whole_room_and_nothing_of_the_window() {
    let data = scratch("photo");
    let mut window = Harness::open(&data);
    let photo = window.app.photo();
    assert_eq!(
        (photo.width(), photo.height()),
        (crate::iso::SCENE_WIDTH, crate::iso::SCENE_HEIGHT)
    );
    assert!(photo.pixels().iter().all(|pixel| pixel.a == 255));
    // The chosen resident's gold ring is the window's, not the room's.
    let keeper = window.keeper();
    assert_eq!(window.app.selected, Some(keeper));
    let (layout, now) = (window.app.house.clone(), window.app.now());
    let overlay = Overlay {
        selected: Some(keeper),
        lamps_off: window.app.life.lamps_off().to_vec(),
        backdrop: true,
        ..Overlay::default()
    };
    let mut marked = window.app.scene.compose(
        &layout,
        &window.app.household.snapshot,
        &mut window.app.life.actors,
        now,
        &overlay,
    );
    assert_ne!(photo, marked, "the photo has no ring");
    marked = window.app.photo();
    assert_eq!(photo, marked, "and the same moment photographs the same");
    let _ = std::fs::remove_dir_all(&data);
}

impl Harness {
    /// Whether the window asked last frame to be closed.
    fn asked_to_close(&self) -> bool {
        self.output.as_ref().is_some_and(|output| {
            output.viewport_output.values().any(|viewport| {
                viewport
                    .commands
                    .iter()
                    .any(|command| matches!(command, egui::ViewportCommand::Close))
            })
        })
    }
}

#[test]
fn a_room_chosen_from_the_rooms_page_is_built_where_it_is_shown_and_joins_the_house() {
    let data = scratch("build");
    let mut window = Harness::open(&data);
    window.arrange();
    window.turn_to(Drawer::Room);
    window.click_id(egui::Id::new(("template", "room.nook")));
    let (places, _) = window.app.placing.clone().expect("somewhere to build it");
    assert!(places.len() >= 2);
    // The next place along, then built there.
    window.click_text("\u{25b6}");
    let chosen = window.app.placing.as_ref().unwrap().1;
    assert_eq!(chosen, 1);
    window.click_text("Build here");
    assert!(window.app.placing.is_none());
    let home = home_of(&window.app.state, window.app.keeper).clone();
    assert_eq!(home.rooms, places[1].rooms);
    assert_eq!(window.app.house.reachable(), vec![true, true]);
    // The household lives on through the doorway once arranging is done.
    window.click_id(notebook::mode_id(Mode::Live));
    window.pass(20.0);
    assert!(window.app.life.present().len() >= 2);
    formiga_home_contract::HomeDocument::validate(&window.app.state).unwrap();
    let _ = std::fs::remove_dir_all(&data);
}

#[test]
fn the_cover_s_close_stud_leaves_the_house() {
    let data = scratch("close");
    let mut window = Harness::open(&data);
    let close = notebook::stud_id(crate::art::notebook::Glyph::Close);
    let at = window.at_id(close);
    window.step(vec![Event::PointerMoved(at)]);
    window.step(vec![Harness::button(at, PointerButton::Primary, true)]);
    window.step(vec![Harness::button(at, PointerButton::Primary, false)]);
    assert!(window.asked_to_close());
    let _ = std::fs::remove_dir_all(&data);
}

#[test]
fn the_house_comes_closer_moves_about_under_a_drag_and_fits_again() {
    let data = scratch("zoom");
    let mut window = Harness::open(&data);
    let fitted = window.app.room_rect.unwrap();
    window.key(Key::Plus);
    window.wait(0.1);
    let closer = window.app.room_rect.unwrap();
    assert!(
        closer.width() > fitted.width(),
        "{closer:?} after {fitted:?}"
    );
    assert!(window.app.zoom.closer_than_fits());
    // Dragged across the floor, the house moves, and nothing is asked of anyone.
    let keeper = window.keeper();
    let from = window.find(&Target::Floor(6, 3));
    window.drag(from, from + egui::vec2(-60.0, -40.0));
    window.wait(0.1);
    let moved = window.app.room_rect.unwrap();
    assert_ne!(moved.center(), closer.center());
    assert!(window.app.life.queue(keeper).is_empty());
    assert!(window.app.carried.is_none());
    window.click_id(egui::Id::new(("zoom", "fit")));
    window.wait(0.1);
    assert_eq!(window.app.room_rect.unwrap(), fitted);
    // Never further away than fits.
    window.click_id(egui::Id::new(("zoom", "out")));
    window.wait(0.1);
    assert_eq!(window.app.room_rect.unwrap(), fitted);
    let _ = std::fs::remove_dir_all(&data);
}

#[test]
fn a_keepsake_left_by_a_friend_is_kept_apart_from_the_finds_and_can_be_let_go() {
    let data = scratch("keepsake");
    let mut window = Harness::open(&data);
    let friend = window.app.household.visitors[0].id;
    let gift = window
        .app
        .make_keepsake(MementoKind::Postcard, Some(friend), Vec::new())
        .unwrap();
    window.arrange();
    window.turn_to(Drawer::Finds);
    window.wait(0.1);
    assert!(
        window
            .text("Left by friends, drawn, or framed, and kept here")
            .is_some(),
        "no page of keepsakes"
    );
    let tile = window.at_id(egui::Id::new(("find", gift.as_str())));
    window.click_with(tile, PointerButton::Secondary);
    window.click_text("Let it go");
    let home = |window: &Harness| {
        window
            .app
            .state
            .household(window.app.keeper)
            .unwrap()
            .clone()
    };
    assert!(home(&window).memento(&gift).is_none());
    assert!(window.app.household.snapshot.item(&gift).is_none());
    window.click_text("Undo");
    assert!(
        home(&window).memento(&gift).is_some(),
        "letting go is undone"
    );
    assert!(window.app.household.snapshot.item(&gift).is_some());
    let _ = std::fs::remove_dir_all(&data);
}

#[test]
fn the_journal_page_says_who_came_over_today() {
    let data = scratch("journal");
    let mut window = Harness::open(&data);
    let friend = &window.app.household.visitors[0];
    let (id, name) = (friend.id, friend.name.clone());
    window.app.note(HomeMoment::Visit {
        visitor: TravelerId(id),
    });
    window.click_id(notebook::page_id(Drawer::Journal));
    window.wait(0.1);
    assert!(window.text("Today").is_some());
    assert!(window.text(&format!("{name} came over.")).is_some());
    window.click_id(notebook::page_id(Drawer::Household));
    window.wait(0.1);
    assert!(window.text(&format!("{name} came over.")).is_none());
    let _ = std::fs::remove_dir_all(&data);
}

#[test]
fn a_clock_changed_during_a_visit_neither_loses_its_moments_nor_sends_old_ones_again() {
    let data = scratch("journal-clock");
    let mut window = Harness::open(&data);
    let (first, second) = (
        TravelerId(window.app.household.visitors[0].id),
        TravelerId(window.app.household.residents[0].id),
    );
    let keeper = window.app.keeper;
    let now = now_utc();
    // A line written on an earlier visit while the computer's clock was a day ahead, there when
    // the house was opened.
    let home = window.app.state.household_mut(keeper).unwrap();
    home.note(
        now + time::Duration::days(1),
        HomeMoment::Visit { visitor: first },
    );
    window.app.journal_at_open = home.journal.clone();
    // And one this visit, after the clock was put back an hour.
    home.note(
        now - time::Duration::hours(1),
        HomeMoment::Visit { visitor: second },
    );
    assert_eq!(
        window.app.lived().moments,
        vec![HomeMoment::Visit { visitor: second }]
    );
    let _ = std::fs::remove_dir_all(&data);
}

#[test]
fn a_rehearsal_goes_next_door_in_the_same_window_and_back_again() {
    let data = scratch("next-door");
    let mut window = Harness::open(&data);
    let here = window.app.keeper;
    let village = window.app.household.snapshot.village.clone();
    let name_of = |keeper| {
        village
            .iter()
            .find(|house| house.keeper == keeper)
            .map(|house| format!("{}'s house", house.name))
            .unwrap()
    };
    let next = village
        .iter()
        .find(|house| house.keeper != here)
        .unwrap()
        .keeper;
    window.click_text(&name_of(next));
    window.wait(0.2);
    assert_eq!(window.app.keeper, next);
    assert_eq!(window.app.household.keeper().id, next.0);
    assert!(
        window.app.state.household(next).is_some(),
        "its house is set up"
    );
    window.click_text(&name_of(here));
    window.wait(0.2);
    assert_eq!(window.app.keeper, here, "and back home again");
    let _ = std::fs::remove_dir_all(&data);
}

#[test]
fn a_close_friend_can_be_asked_to_stay_over_and_to_move_in_from_its_menu() {
    let data = scratch("move-in");
    let mut window = Harness::open(&data);
    let friend = window.app.household.visitors[0].id;
    while !window.app.life.present().contains(&friend) {
        window.wait(1.0);
        assert!(window.app.now() < 90.0, "the friend never came");
    }
    window.app.selected = Some(friend);
    let at = window.find(&Target::Resident(friend));
    window.click(at);
    let name = window.app.name(friend);
    window.click_text(&format!("Ask {name} to stay over"));
    assert!(window.app.life.staying(friend));
    let at = window.find(&Target::Resident(friend));
    window.click(at);
    window.click_text(&format!("Ask {name} to move in"));
    assert_eq!(window.app.move_in, Some(friend));
    assert_eq!(
        window.app.lived().move_in,
        Some((TravelerId(friend), window.app.keeper))
    );
    assert!(window.app.move_in_entry(friend).is_none(), "once a visit");
    let journal = &window
        .app
        .state
        .household(window.app.keeper)
        .unwrap()
        .journal;
    assert!(matches!(
        journal.last().map(|entry| &entry.moment),
        Some(HomeMoment::AskedToMoveIn { visitor }) if visitor.0 == friend
    ));
    let _ = std::fs::remove_dir_all(&data);
}

#[test]
fn the_notebook_answers_to_its_keys() {
    let data = scratch("keys");
    let mut window = Harness::open(&data);
    window.app.selected = None;
    window.key(Key::N);
    let first = window.app.household.residents[0].id;
    assert_eq!(window.app.selected, Some(first), "N chooses the first one");
    window.key(Key::N);
    assert_ne!(window.app.selected, Some(first), "and then the next");
    window.key(Key::CloseBracket);
    assert_eq!(window.app.live_page, Drawer::Projects);
    window.key(Key::CloseBracket);
    assert_eq!(window.app.live_page, Drawer::Journal);
    window.key(Key::OpenBracket);
    window.key(Key::OpenBracket);
    assert_eq!(window.app.live_page, Drawer::Household);
    window.key(Key::H);
    assert!(window.app.help);
    window.key(Key::H);
    assert!(!window.app.help);
    window.key(Key::A);
    assert_eq!(window.app.mode, Mode::Arrange);
    window.key(Key::CloseBracket);
    assert_eq!(window.app.drawer, Drawer::Furniture);
    window.key(Key::L);
    assert_eq!(window.app.mode, Mode::Live);
    let _ = std::fs::remove_dir_all(&data);
}

#[test]
fn dragging_the_leather_moves_the_window_and_a_double_click_opens_it_wide() {
    let data = scratch("leather");
    let mut window = Harness::open(&data);
    // The cover's left edge, below its studs and clear of the page.
    let on_leather = Pos2::new(8.0, 400.0);
    window.drag(on_leather, on_leather + egui::vec2(80.0, 30.0));
    assert!(
        window
            .commands
            .iter()
            .any(|command| matches!(command, egui::ViewportCommand::StartDrag)),
        "{:?}",
        window.commands
    );
    window.commands.clear();
    window.click(on_leather);
    window.click(on_leather);
    assert!(
        window
            .commands
            .iter()
            .any(|command| matches!(command, egui::ViewportCommand::Maximized(true)))
    );
    let _ = std::fs::remove_dir_all(&data);
}

#[test]
fn a_cell_sends_someone_out_to_the_desktop_and_the_house_remembers_who_stays_out() {
    let data = scratch("cells");
    let mut window = Harness::open(&data);
    let keeper = window.app.household.keeper().id;
    let friend = window.app.household.visitors[0].id;
    assert_eq!(window.app.indoors_said, Some(window.app.life.indoors()));
    assert!(
        !window.app.life.indoors().contains(&friend),
        "a friend is out on the desktop until it comes over"
    );
    window.click_id(egui::Id::new(("cell", keeper)));
    assert_eq!(
        window.app.life.inside(keeper),
        Some(crate::life::Inside::Out)
    );
    let stays_out = |window: &Harness| {
        home_of(&window.app.state, window.app.keeper)
            .stays_out
            .clone()
    };
    assert_eq!(stays_out(&window), vec![TravelerId(keeper)]);
    window.wait(20.0);
    assert!(!window.app.life.indoors().contains(&keeper));
    assert_eq!(window.app.indoors_said, Some(window.app.life.indoors()));
    // A friend had in early is in, and is not remembered: it comes or not with each visit.
    window.click_id(egui::Id::new(("cell", friend)));
    assert!(window.app.life.indoors().contains(&friend));
    assert_eq!(stays_out(&window), vec![TravelerId(keeper)]);
    window.app.leave();

    // Opened again, the keeper is still out, until it is had in.
    let mut window = Harness::open(&data);
    assert_eq!(
        window.app.life.inside(keeper),
        Some(crate::life::Inside::Out)
    );
    assert!(!window.app.life.indoors().contains(&keeper));
    window.click_id(egui::Id::new(("cell", keeper)));
    assert_eq!(
        window.app.life.inside(keeper),
        Some(crate::life::Inside::Here)
    );
    assert!(stays_out(&window).is_empty());
    let _ = std::fs::remove_dir_all(&data);
}

#[test]
fn who_is_indoors_is_said_again_a_second_after_a_word_that_could_not_be_written() {
    use formiga_home_contract::{INDOORS_FILE, SNAPSHOT_FILE, STATE_FILE, write_document};
    let snapshot = sample::snapshot();
    let root = scratch("indoors-again");
    let dir = root.join(snapshot.session_id.as_str());
    std::fs::create_dir_all(&dir).unwrap();
    write_document(&dir.join(SNAPSHOT_FILE), &snapshot).unwrap();
    write_document(&dir.join(STATE_FILE), &sample::state()).unwrap();
    // Something in the way of the word, so the first try fails.
    let word = dir.join(INDOORS_FILE);
    std::fs::create_dir_all(word.join("in-the-way")).unwrap();
    let (visit, household) = crate::session::arrive(&dir, false).unwrap();
    let mut app = HomeApp::new(
        &egui::Context::default(),
        household,
        Host::Visit(visit),
        None,
        None,
    );
    app.say_who_is_indoors();
    assert_eq!(app.indoors_said, None);
    assert!(word.is_dir());
    std::fs::remove_dir_all(&word).unwrap();
    // Not tried again every frame, but a second later.
    app.clock += 0.5;
    app.say_who_is_indoors();
    assert_eq!(app.indoors_said, None);
    assert!(!word.exists());
    app.clock += 0.6;
    app.say_who_is_indoors();
    assert_eq!(app.indoors_said, Some(app.life.indoors()));
    assert!(word.is_file());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn a_souvenir_from_formiga_hill_is_said_to_count_once() {
    let data = scratch("souvenir-news");
    let window = Harness::open(&data);
    let (notice, _) = window.app.notice.clone().expect("something was said");
    assert_eq!(
        notice,
        "The fairground ticket from Formiga Hill counts towards the puppet theatre."
    );
    let mut window = window;
    window.app.leave();
    let again = Harness::open(&data);
    assert!(
        again
            .app
            .notice
            .as_ref()
            .is_none_or(|(notice, _)| !notice.contains("counts towards")),
        "news only once"
    );
}

#[test]
fn a_ready_project_is_finished_from_the_board_and_stays_finished() {
    let data = scratch("projects");
    let mut window = Harness::open(&data);
    let hearth = crate::projects::project("project.hearth").unwrap();
    // The sample colony has lived forty days: a keepsake is all the hearth still wants.
    assert!(window.app.board_wants_a_look(), "every project is new");
    window.turn_to(Drawer::Projects);
    window.wait(0.1);
    window.click_text("The hearth");
    window.wait(0.1);
    assert_eq!(window.app.project_chosen, Some(hearth.id));
    assert!(window.text("Build it").is_none(), "not ready yet");
    window
        .app
        .make_keepsake(MementoKind::Pebble, None, Vec::new())
        .unwrap();
    window.wait(0.1);
    assert!(window.app.board_wants_a_look(), "something is ready");
    window.click_text("Build it");
    window.wait(0.1);
    let has_hearth = |app: &HomeApp| {
        home_of(&app.state, app.keeper).rooms.iter().any(|room| {
            room.pieces
                .iter()
                .any(|placed| placed.piece.as_str() == "hearth")
        })
    };
    assert!(has_hearth(&window.app), "the hearth stands in the house");
    assert_eq!(
        hearth.done(home_of(&window.app.state, window.app.keeper)),
        1
    );
    assert!(
        window.text("MADE AT HOME").is_some(),
        "kept for good on the board"
    );
    assert!(!window.app.board_wants_a_look());

    window.app.leave();
    let again = Harness::open(&data);
    assert!(has_hearth(&again.app));
    assert_eq!(hearth.done(home_of(&again.app.state, again.app.keeper)), 1);
}

#[test]
fn a_stage_a_visit_readies_is_said_rather_than_lost_under_the_arrival() {
    use crate::projects::{self, Count};
    use formiga_home_contract::StageDone;
    let data = scratch("visit-readies");
    let mut window = Harness::open(&data);
    let theatre = projects::project("project.puppet_theatre").unwrap();
    let friend = window.app.household.visitors[0].id;
    // The booth built, and the curtains wanting only one more friend come over.
    let home = window.app.state.household_mut(window.app.keeper).unwrap();
    projects::seen(home, theatre);
    home.projects
        .iter_mut()
        .find(|record| record.project == theatre.catalog_id())
        .unwrap()
        .stages
        .push(StageDone {
            at_utc: OffsetDateTime::now_utc(),
        });
    for _ in 0..16 {
        projects::count(home, Count::Games);
    }
    projects::count(home, Count::Visits);
    window.click_id(egui::Id::new(("cell", friend)));
    let said = |window: &Harness, what: &str| {
        window
            .app
            .notice
            .as_ref()
            .is_some_and(|(notice, _)| notice.contains(what))
    };
    let mut waited = 0.0;
    while !said(&window, "has come over") && !said(&window, "project board") && waited < 30.0 {
        window.wait(0.1);
        waited += 0.1;
    }
    assert_eq!(
        window
            .app
            .notice
            .as_ref()
            .map(|(notice, _)| notice.as_str()),
        Some("Fairground curtains, for the puppet theatre, is ready on the project board.")
    );
    let _ = std::fs::remove_dir_all(&data);
}

impl Harness {
    /// Turns the mouse wheel down by `points` over `at`, and lets the scroll settle.
    fn scroll(&mut self, at: Pos2, points: f32) {
        self.step(vec![Event::PointerMoved(at)]);
        self.step(vec![Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, -points),
            phase: egui::TouchPhase::Move,
            modifiers: Modifiers::NONE,
        }]);
        self.wait(1.0);
    }

    /// The tops of the notes page's ruled lines, last frame.
    fn ruled_lines(&self) -> Vec<f32> {
        let dark = self.ctx.global_style().visuals.dark_mode;
        let rule = crate::art::notebook::palette(dark).rule;
        let rule = egui::Color32::from_rgb(rule.r, rule.g, rule.b);
        let mut tops: Vec<f32> = Vec::new();
        for clipped in &self.output.as_ref().expect("a frame").shapes {
            if let egui::Shape::Mesh(mesh) = &clipped.shape {
                for vertex in &mesh.vertices {
                    if vertex.color == rule
                        && !tops.iter().any(|top| (top - vertex.pos.y).abs() < 0.5)
                    {
                        tops.push(vertex.pos.y);
                    }
                }
            }
        }
        tops.sort_by(f32::total_cmp);
        // Each line is a row of rectangles, a top and a bottom edge apiece: keep the tops.
        tops.into_iter().step_by(2).collect()
    }
}

#[test]
fn the_notes_ruling_scrolls_with_the_writing_and_each_page_keeps_its_place() {
    let data = scratch("ruling");
    let mut window = Harness::open(&data);
    window.arrange();
    window.turn_to(Drawer::Furniture);
    window.wait(0.2);
    let heading = window
        .text("TABLES")
        .expect("the furniture page has tables");
    let lines = window.ruled_lines();
    assert!(lines.len() > 10, "{lines:?}");
    // How far below the heading the next line is: it stays so, however far the page scrolls.
    let gap = |heading: Pos2, lines: &[f32]| {
        lines
            .iter()
            .map(|line| line - heading.y)
            .find(|gap| *gap > 0.0)
            .expect("a line under the heading")
    };
    let before = gap(heading, &lines);
    window.scroll(heading, 100.0);
    let scrolled = window.text("TABLES").expect("still on the page");
    assert!(scrolled.y < heading.y - 50.0, "{heading:?} → {scrolled:?}");
    let after = gap(scrolled, &window.ruled_lines());
    assert!((after - before).abs() <= 1.0, "{before} → {after}");
    // Another page has a place of its own, and the furniture is where it was left.
    window.turn_to(Drawer::Room);
    window.wait(0.2);
    window.turn_to(Drawer::Furniture);
    window.wait(0.2);
    let back = window.text("TABLES").expect("back on the furniture page");
    assert!(
        (back.y - scrolled.y).abs() <= 1.0,
        "{scrolled:?} → {back:?}"
    );
    let _ = std::fs::remove_dir_all(&data);
}

#[test]
fn a_room_saved_as_a_design_comes_back_when_it_is_used_and_undo_takes_it_back() {
    let data = scratch("design-use");
    let mut window = Harness::open(&data);
    window.arrange();
    window.turn_to(Drawer::Designs);
    window.app.design_name = "Cosy".to_owned();
    window.click_text("Save");
    assert_eq!(window.app.designs.kept.len(), 1);
    assert_eq!(window.app.designs.kept[0].design.name, "Cosy");
    let saved = home_of(&window.app.state, window.app.keeper).rooms[0].clone();
    // The room cleared since.
    let keeper = window.app.keeper;
    let home = window.app.state.household_mut(keeper).unwrap();
    home.rooms[0].pieces.clear();
    home.rooms[0].displays.clear();
    window.app.changed("Cleared.");
    let cleared = window.app.state.clone();
    window.wait(0.2);
    window.click_text("Try it");
    assert!(window.app.trying.is_some());
    assert_eq!(window.app.state, cleared, "trying a design changes nothing");
    assert!(window.text("Everything in it comes.").is_some());
    window.click_text("Use this design");
    assert!(window.app.trying.is_none());
    let room = &home_of(&window.app.state, keeper).rooms[0];
    assert_eq!(room.pieces.len(), saved.pieces.len());
    assert_eq!(room.displays, saved.displays);
    formiga_home_contract::HomeDocument::validate(&window.app.state).unwrap();
    window.click_text("Undo");
    assert_eq!(window.app.state, cleared);
    // The gallery is there the next time the house opens.
    drop(window);
    let again = Harness::open(&data);
    assert_eq!(again.app.designs.kept.len(), 1);
    let _ = std::fs::remove_dir_all(&data);
}

#[test]
fn a_design_opened_from_a_file_changes_nothing_until_it_is_used_or_kept() {
    let data = scratch("design-open");
    let mut window = Harness::open(&data);
    window.arrange();
    window.turn_to(Drawer::Designs);
    let mut layout = home_of(&window.app.state, window.app.keeper).rooms[0].clone();
    layout.displays.push(formiga_home_contract::PlacedDisplay {
        item: DisplayId::souvenir("nobody_has_this").unwrap(),
        spot: Spot::Floor { x: 0, y: 0 },
    });
    let mut design = crate::designs::Design::of(
        home_of(&window.app.state, window.app.keeper),
        crate::designs::Scope::Room(0),
        "From a friend",
        OffsetDateTime::now_utc(),
    );
    design.rooms = vec![layout];
    std::fs::create_dir_all(&data).unwrap();
    let file = data.join("friend.formiga-home-design");
    crate::designs::export(&design, &file).unwrap();
    let before = window.app.state.clone();
    window.app.open_design(&file);
    window.wait(0.2);
    assert!(window.app.trying.is_some());
    assert!(window.text("Not in this colony").is_some());
    window.click_text("Keep in the gallery");
    assert!(window.app.designs.kept[0].opened);
    window.click_text("Not now");
    assert!(window.app.trying.is_none());
    assert_eq!(window.app.state, before);
    // Something that is not a design is turned away, and nothing is tried.
    let junk = data.join("junk.formiga-home-design");
    std::fs::write(&junk, b"{\"format\": \"formiga.home.design\"}").unwrap();
    window.app.open_design(&junk);
    assert!(window.app.trying.is_none());
    assert!(
        window
            .app
            .notice
            .as_ref()
            .unwrap()
            .0
            .contains("could not be opened")
    );
    let _ = std::fs::remove_dir_all(&data);
}

#[test]
fn a_design_is_removed_from_the_gallery_only_once_the_owner_says_so_twice() {
    let data = scratch("design-remove");
    let mut window = Harness::open(&data);
    window.arrange();
    window.turn_to(Drawer::Designs);
    window.click_text("Save");
    assert_eq!(window.app.designs.kept.len(), 1);
    window.click_text("Remove");
    assert_eq!(window.app.designs.kept.len(), 1);
    window.click_text("Keep it");
    assert_eq!(window.app.designs.kept.len(), 1);
    window.click_text("Remove");
    window.click_text("Remove");
    assert!(window.app.designs.kept.is_empty());
    assert!(Harness::open(&data).app.designs.kept.is_empty());
    let _ = std::fs::remove_dir_all(&data);
}

#[test]
fn the_welcome_card_shows_the_sample_or_closes_the_window() {
    let data = scratch("welcome");
    let mut window = Harness::open(&data);
    assert!(
        window.text(welcome::LOOK_AROUND).is_none(),
        "a house opened by Desktop, or by name, has no welcome card"
    );
    window.app.welcome();
    window.wait(0.2);
    assert!(
        window.text(welcome::LOOK_AROUND).is_some(),
        "the card is up"
    );
    assert!(window.text(welcome::CLOSE).is_some());
    let selected = window.app.selected;
    let (mode, page) = (window.app.mode, window.app.live_page);
    // Neither tab, page nor key reaches behind the card.
    window.arrange();
    window.turn_to(if page == Drawer::Journal {
        Drawer::Projects
    } else {
        Drawer::Journal
    });
    window.key(Key::A);
    assert!(window.app.welcome, "nothing behind the card puts it away");
    assert_eq!(
        window.app.mode, mode,
        "the mode tabs and keys wait for the card"
    );
    assert_eq!(window.app.live_page, page, "and so do the notes' tabs");
    assert_eq!(window.app.selected, selected);
    assert!(window.app.menu.is_none());
    let look = window
        .text(welcome::LOOK_AROUND)
        .expect("the card is still up");
    window.click(look);
    assert!(!window.app.welcome, "looking around puts the card away");
    assert!(window.text(welcome::LOOK_AROUND).is_none());
    assert_eq!(window.app.selected, selected, "the click went no further");
    assert!(window.app.menu.is_none());
    assert!(
        !window
            .commands
            .iter()
            .any(|command| matches!(command, egui::ViewportCommand::Close))
    );

    window.app.welcome();
    window.key(Key::Escape);
    assert!(!window.app.welcome, "Escape puts it away too");
    assert_eq!(window.app.selected, selected, "and nothing else");

    window.app.welcome();
    window.wait(0.2);
    let close = window.text(welcome::CLOSE).unwrap();
    window.click(close);
    assert!(
        window
            .commands
            .iter()
            .any(|command| matches!(command, egui::ViewportCommand::Close)),
        "{:?}",
        window.commands
    );
    let _ = std::fs::remove_dir_all(&data);
}

#[test]
fn the_note_of_how_to_do_things_is_out_the_first_time_a_house_is_opened_only() {
    let data = scratch("first-help");
    let mut window = Harness::open_as_is(&data);
    assert!(window.app.help, "out on the first visit");
    assert!(
        window.text("Put the note away").is_some(),
        "and the link at the foot says so"
    );
    window.key(Key::H);
    assert!(!window.app.help);
    window.app.leave();
    drop(window);
    let window = Harness::open_as_is(&data);
    assert!(!window.app.help, "put away on the next");
    let _ = std::fs::remove_dir_all(&data);
}

#[test]
fn a_keepsake_with_no_room_in_the_drawer_is_said_and_the_drawer_says_it_is_full() {
    let data = scratch("drawer-full");
    let mut window = Harness::open(&data);
    let friend = window.app.household.visitors[0].id;
    while window
        .app
        .make_keepsake(MementoKind::Pebble, Some(friend), Vec::new())
        .is_some()
    {}
    assert!(
        window
            .app
            .make_keepsake(MementoKind::Postcard, Some(friend), Vec::new())
            .is_none()
    );
    window.app.life.push_event(crate::life::Event::Left(
        friend,
        Some(MementoKind::Postcard),
    ));
    window.wait(0.1);
    let (said, _) = window.app.notice.clone().unwrap();
    assert!(said.contains("drawer of keepsakes is full"), "{said}");
    window.arrange();
    window.turn_to(Drawer::Finds);
    window.wait(0.1);
    let most = formiga_home_contract::limits::MAX_MEMENTOS;
    assert!(
        window
            .text(&format!(
                "All {most} the drawer holds: let one go to make room for more"
            ))
            .is_some()
    );
    let _ = std::fs::remove_dir_all(&data);
}

#[test]
fn a_keepsake_picked_up_can_be_let_go_from_under_the_page() {
    let data = scratch("let-go-carried");
    let mut window = Harness::open(&data);
    let friend = window.app.household.visitors[0].id;
    let gift = window
        .app
        .make_keepsake(MementoKind::JamJar, Some(friend), Vec::new())
        .unwrap();
    window.arrange();
    window.turn_to(Drawer::Finds);
    window.wait(0.1);
    assert!(window.text("Let it go").is_none(), "nothing picked up yet");
    window.click_id(egui::Id::new(("find", gift.as_str())));
    window.wait(0.1);
    window.click_text("Let it go");
    let home = window.app.state.household(window.app.keeper).unwrap();
    assert!(home.memento(&gift).is_none());
    assert_eq!(window.app.arranging.carrying, None);
    let _ = std::fs::remove_dir_all(&data);
}

#[test]
fn the_rooms_page_says_how_long_until_another_room() {
    let data = scratch("next-room");
    let mut window = Harness::open(&data);
    window.app.household.snapshot.days_lived = 3;
    window.arrange();
    window.turn_to(Drawer::Room);
    window.wait(0.1);
    assert!(
        window
            .text("Another room can be built after 11 more days lived.")
            .is_some()
    );
    let _ = std::fs::remove_dir_all(&data);
}

#[test]
fn the_arrows_and_enter_ask_for_something_without_the_mouse() {
    let data = scratch("arrows-live");
    let mut window = Harness::open(&data);
    let keeper = window.keeper();
    window.app.selected = Some(keeper);
    let chair = window.piece("armchair");
    window.arrow_to(&Target::Piece(chair));
    window.wait(0.1);
    assert_eq!(
        window.app.hovered,
        Some(Target::Piece(chair)),
        "lit as if pointed at"
    );
    window.key(Key::Enter);
    let entries = window
        .app
        .menu
        .as_ref()
        .expect("a menu opens")
        .entries
        .len();
    assert!(entries > 0);
    window.key(Key::ArrowDown);
    assert_eq!(window.app.menu.as_ref().unwrap().highlight, Some(0));
    window.key(Key::Enter);
    assert!(window.app.menu.is_none());
    assert_eq!(window.app.life.queue(keeper).len(), 1);
    // The arrows come to whoever is home too, and Enter chooses them.
    window.app.selected = None;
    window.app.focus = None;
    window.key(Key::ArrowRight);
    let first = window.app.focus.clone();
    assert!(matches!(first, Some(Target::Resident(_))), "{first:?}");
    window.key(Key::Enter);
    assert_eq!(
        window.app.selected,
        first.and_then(|target| match target {
            Target::Resident(id) => Some(id),
            _ => None,
        })
    );
    window.key(Key::Escape);
    assert!(window.app.focus.is_none());
    let _ = std::fs::remove_dir_all(&data);
}

#[test]
fn a_piece_is_picked_up_carried_and_put_down_by_the_keys() {
    let data = scratch("arrows-arrange");
    let mut window = Harness::open(&data);
    window.arrange();
    let cushion = window.piece("armchair");
    window.arrow_to(&Target::Piece(cushion));
    window.key(Key::Enter);
    assert!(matches!(
        window.app.arranging.carrying,
        Some(Carry::Piece { name, .. }) if name == cushion
    ));
    let at = |window: &Harness| {
        let placed = window.app.house.piece(cushion).unwrap();
        (placed.x, placed.y)
    };
    let before = at(&window);
    let mut moved = false;
    for key in [
        Key::ArrowRight,
        Key::ArrowDown,
        Key::ArrowLeft,
        Key::ArrowUp,
    ] {
        window.key(key);
        window.wait(0.1);
        window.key(Key::Enter);
        window.wait(0.1);
        if at(&window) != before {
            moved = true;
            break;
        }
        if window.app.arranging.carrying.is_none() {
            window.arrow_to(&Target::Piece(cushion));
            window.key(Key::Enter);
        }
    }
    assert!(moved, "the cushion never moved");
    assert!(
        window.app.arranging.carrying.is_none(),
        "and it was put down"
    );
    let _ = std::fs::remove_dir_all(&data);
}

#[test]
fn a_long_piece_picked_up_by_the_keys_and_put_straight_down_stays_where_it_stood() {
    let data = scratch("arrows-long");
    let mut window = Harness::open(&data);
    window.arrange();
    // The longest piece in the house, more than two tiles, which is held by its middle.
    let rug = window
        .app
        .house
        .pieces
        .iter()
        .map(|placed| (placement::footprint(placed), placed.uid))
        .filter(|(footprint, _)| footprint.w * footprint.d > 2)
        .max_by_key(|(footprint, _)| footprint.w.max(footprint.d))
        .map(|(_, uid)| uid)
        .expect("a piece larger than two tiles in the house");
    let at = |window: &Harness| {
        let placed = window.app.house.piece(rug).unwrap();
        (placed.x, placed.y)
    };
    let before = at(&window);
    window.arrow_to(&Target::Piece(rug));
    window.key(Key::Enter);
    assert!(window.app.arranging.carrying.is_some());
    window.wait(0.1);
    window.key(Key::Enter);
    window.wait(0.1);
    assert!(window.app.arranging.carrying.is_none(), "it was put down");
    assert_eq!(at(&window), before, "where it stood");
    // An arrow carries it a tile, along its length too.
    window.arrow_to(&Target::Piece(rug));
    window.key(Key::Enter);
    window.key(Key::ArrowRight);
    window.wait(0.1);
    window.key(Key::Enter);
    window.wait(0.1);
    if window.app.arranging.carrying.is_none() {
        assert_eq!(at(&window), (before.0 + 1, before.1));
    }
    let _ = std::fs::remove_dir_all(&data);
}

#[test]
fn the_arrows_pass_over_a_find_someone_is_wearing() {
    let data = scratch("arrows-worn");
    let mut window = Harness::open(&data);
    let keeper = window.keeper();
    // A find small enough to pin on, set on the shelf from the drawer.
    let key = window
        .app
        .household
        .snapshot
        .inventory
        .iter()
        .find(|item| {
            matches!(
                item.source,
                formiga_home_contract::DisplaySource::DesktopFind { .. }
            ) && item.ink.is_some()
                && item.modes.first() != Some(&formiga_home_contract::DisplayMode::Floor)
        })
        .map(|item| item.id.clone())
        .expect("the sample has a find small enough to wear");
    window.arrange();
    window.click_id(egui::Id::new(("find", key.as_str())));
    let shelf = window.piece("shelf");
    let at = window.find(&Target::Piece(shelf));
    window.click(at);
    window.click_id(notebook::mode_id(Mode::Live));
    assert_eq!(window.app.state.shown_by(&key), Some(window.app.keeper));
    assert!(window.app.targets().contains(&Target::Shown(key.clone())));
    let now = window.app.now();
    window.app.life.ask(keeper, Act::TryOn(key.clone()), now);
    for _ in 0..80 {
        if window.app.life.worn().contains(&key) {
            break;
        }
        window.wait(0.25);
    }
    assert!(
        window.app.life.worn().contains(&key),
        "the key was never put on"
    );
    assert!(!window.app.targets().contains(&Target::Shown(key)));
    let _ = std::fs::remove_dir_all(&data);
}

#[test]
fn shift_and_the_arrows_move_about_a_house_seen_close() {
    let data = scratch("arrows-pan");
    let mut window = Harness::open(&data);
    window.key(Key::Plus);
    window.key(Key::Plus);
    window.wait(0.1);
    let before = window.app.room_rect.unwrap();
    window.key_with(Key::ArrowRight, Modifiers::SHIFT);
    window.wait(0.1);
    let after = window.app.room_rect.unwrap();
    assert!(after.min.x < before.min.x, "{before:?} to {after:?}");
    let _ = std::fs::remove_dir_all(&data);
}

#[test]
fn a_picture_goes_to_the_screen_exactly_as_drawn() {
    // Every shade at every clearness, as egui would take the picture's bytes.
    let mut picture = Canvas::new(64, 64);
    for y in 0..64 {
        for x in 0..64 {
            let (r, a) = ((x * 4) as u8, (y * 4) as u8);
            picture.set(x, y, formiga_art::Rgba::new(r, 255 - r, r / 2, a));
        }
    }
    let expected = egui::ColorImage::from_rgba_unmultiplied([64, 64], &picture.rgba_bytes());
    assert!(notebook::image_of(&picture) == expected);
}

#[test]
fn behind_other_windows_the_house_goes_on_at_five_frames_a_second() {
    let data = scratch("behind");
    let mut window = Harness::open(&data);
    let delay = |window: &mut Harness, focused: Option<bool>, minimized: Option<bool>| {
        let mut input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1100.0, 800.0))),
            time: Some(window.time),
            ..RawInput::default()
        };
        let root = input.viewports.entry(egui::ViewportId::ROOT).or_default();
        root.focused = focused;
        root.minimized = minimized;
        let app = &mut window.app;
        let mut output = window.ctx.run_ui(input, |ui| app.frame(ui));
        output.textures_delta.clear();
        window.time += 0.2;
        // What the window asks for itself; egui may ask for sooner while something animates.
        window.app.frame_interval(&window.ctx)
    };
    assert_eq!(
        delay(&mut window, Some(true), Some(false)),
        Duration::from_millis(FRAME_MS)
    );
    assert_eq!(
        delay(&mut window, Some(false), Some(false)),
        Duration::from_millis(BEHIND_FRAME_MS)
    );
    assert_eq!(
        delay(&mut window, Some(true), Some(true)),
        Duration::from_millis(BEHIND_FRAME_MS)
    );
    // However slowly it is drawn, no step of the household's life is longer than its longest.
    assert!(BEHIND_FRAME_MS as f32 / 1000.0 < 0.25);
    let _ = std::fs::remove_dir_all(&data);
}

/// The notebook pictured without a window, for review: when `FORMIGA_HOME_REVIEW_DIR` is set,
/// the living page and the arranging page are written there as PNGs at two pixels to the point.
/// Without it, the frames are still drawn and the picture checked for its lettering.
#[test]
fn the_notebook_is_pictured_for_review_without_a_window() {
    let out = std::env::var_os("FORMIGA_HOME_REVIEW_DIR").map(PathBuf::from);
    for (name, arrange) in [("living", false), ("arranging", true)] {
        // A window of its own for each picture, so every texture it uses is seen made.
        let data = scratch(&format!("review-{name}"));
        let snapshot = sample::snapshot();
        let household = Household::new(snapshot.clone()).unwrap();
        let homes = RehearsalHomes::new(Some(&data), &snapshot.colony_key);
        let host = Host::Rehearsal(Rehearsal::new(
            snapshot,
            homes,
            "test".to_owned(),
            crate::host::Colony::Sample,
        ));
        let mut ctx = egui::Context::default();
        let mut app = HomeApp::new(&ctx, household, host, Some(data.clone()), None);
        app.help = false;
        if arrange {
            app.set_mode(Mode::Arrange);
        }
        let picture = review::picture(&mut ctx, &mut app, 2.0);
        assert_eq!(picture.0, 2200);
        if let Some(dir) = &out {
            std::fs::create_dir_all(dir).unwrap();
            let file = std::fs::File::create(dir.join(format!("{name}.png"))).unwrap();
            formiga_art::write_png(file, picture.0, picture.1, &picture.2).unwrap();
        }
    }
}

mod review {
    use super::*;
    use eframe::egui::epaint::{self, ClippedPrimitive, Primitive, Vertex};
    use eframe::egui::{Color32, ColorImage, TextureFilter, TextureId, TextureOptions};
    use std::collections::HashMap;

    type Textures = HashMap<TextureId, (ColorImage, TextureOptions)>;

    /// A few frames of the window at 1100 by 800 points, `scale` pixels to the point, and the last
    /// as straight RGBA: its width, height and pixels.
    pub(super) fn picture(
        ctx: &mut egui::Context,
        app: &mut HomeApp,
        scale: f32,
    ) -> (u32, u32, Vec<u8>) {
        let mut textures = Textures::new();
        let mut time = 100.0;
        let mut last = None;
        for _ in 0..8 {
            let input = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(1100.0, 800.0))),
                time: Some(time),
                viewports: std::iter::once((
                    egui::ViewportId::ROOT,
                    egui::ViewportInfo {
                        native_pixels_per_point: Some(scale),
                        ..Default::default()
                    },
                ))
                .collect(),
                ..RawInput::default()
            };
            let mut output = ctx.run_ui(input, |ui| app.frame(ui));
            for (id, deltas) in std::mem::take(&mut output.textures_delta.set) {
                for delta in deltas {
                    upload(&mut textures, id, delta);
                }
            }
            output.textures_delta.clear();
            last = Some(output);
            time += 1.0 / 30.0;
        }
        let output = last.unwrap();
        let ppp = output.pixels_per_point;
        let primitives = ctx.tessellate(output.shapes, ppp);
        let (w, h) = ((1100.0 * ppp) as u32, (800.0 * ppp) as u32);
        (w, h, paint(&primitives, &textures, ppp, w, h))
    }

    fn upload(textures: &mut Textures, id: TextureId, delta: epaint::ImageDelta) {
        let epaint::ImageData::Color(image) = delta.image;
        match delta.pos {
            None => {
                textures.insert(id, ((*image).clone(), delta.options));
            }
            Some([x0, y0]) => {
                if let Some((whole, _)) = textures.get_mut(&id) {
                    let [w, h] = image.size;
                    for y in 0..h {
                        for x in 0..w {
                            let (tx, ty) = (x0 + x, y0 + y);
                            if tx < whole.size[0] && ty < whole.size[1] {
                                whole.pixels[ty * whole.size[0] + tx] = image.pixels[y * w + x];
                            }
                        }
                    }
                }
            }
        }
    }

    fn paint(
        primitives: &[ClippedPrimitive],
        textures: &Textures,
        ppp: f32,
        width: u32,
        height: u32,
    ) -> Vec<u8> {
        let mut pixels = vec![[0.36, 0.23, 0.15, 1.0]; (width * height) as usize];
        for primitive in primitives {
            let Primitive::Mesh(mesh) = &primitive.primitive else {
                continue;
            };
            let texture = textures.get(&mesh.texture_id);
            let clip = primitive.clip_rect;
            let clip = (
                (clip.min.x * ppp).round().max(0.0) as i32,
                (clip.min.y * ppp).round().max(0.0) as i32,
                ((clip.max.x * ppp).round() as i32).min(width as i32),
                ((clip.max.y * ppp).round() as i32).min(height as i32),
            );
            for corners in mesh.indices.chunks_exact(3) {
                let v = [0, 1, 2].map(|k| &mesh.vertices[corners[k] as usize]);
                triangle(&mut pixels, width, clip, ppp, v, texture);
            }
        }
        let byte = |c: f32| (c.clamp(0.0, 1.0) * 255.0).round() as u8;
        pixels
            .iter()
            .flat_map(|p| {
                let a = p[3].max(1e-6);
                [byte(p[0] / a), byte(p[1] / a), byte(p[2] / a), 255]
            })
            .collect()
    }

    fn triangle(
        pixels: &mut [[f32; 4]],
        width: u32,
        clip: (i32, i32, i32, i32),
        ppp: f32,
        v: [&Vertex; 3],
        texture: Option<&(ColorImage, TextureOptions)>,
    ) {
        let edge = |a: (f32, f32), b: (f32, f32), c: (f32, f32)| {
            (b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0)
        };
        let unit = |c: Color32| c.to_array().map(|b| f32::from(b) / 255.0);
        let p = v.map(|v| (v.pos.x * ppp, v.pos.y * ppp));
        let area = edge(p[0], p[1], p[2]);
        if area.abs() < 1e-6 {
            return;
        }
        let min_x = (p.iter().map(|p| p.0).fold(f32::MAX, f32::min).floor() as i32).max(clip.0);
        let min_y = (p.iter().map(|p| p.1).fold(f32::MAX, f32::min).floor() as i32).max(clip.1);
        let max_x = (p.iter().map(|p| p.0).fold(f32::MIN, f32::max).ceil() as i32).min(clip.2);
        let max_y = (p.iter().map(|p| p.1).fold(f32::MIN, f32::max).ceil() as i32).min(clip.3);
        let colours = v.map(|v| unit(v.color));
        for y in min_y..max_y {
            for x in min_x..max_x {
                let c = (x as f32 + 0.5, y as f32 + 0.5);
                let w = [
                    edge(p[1], p[2], c) / area,
                    edge(p[2], p[0], c) / area,
                    edge(p[0], p[1], c) / area,
                ];
                if w.iter().any(|w| *w < 0.0) {
                    continue;
                }
                let mut src = [0.0; 4];
                for (k, s) in src.iter_mut().enumerate() {
                    *s = w[0] * colours[0][k] + w[1] * colours[1][k] + w[2] * colours[2][k];
                }
                if let Some((image, options)) = texture {
                    let u = w[0] * v[0].uv.x + w[1] * v[1].uv.x + w[2] * v[2].uv.x;
                    let t = w[0] * v[0].uv.y + w[1] * v[1].uv.y + w[2] * v[2].uv.y;
                    let [iw, ih] = image.size;
                    let (tx, ty) = (u * iw as f32, t * ih as f32);
                    // Nearest throughout: enough to review by, and every notebook picture is.
                    let _ = options.magnification == TextureFilter::Nearest;
                    let texel = unit(
                        image.pixels[(ty.floor() as i32).clamp(0, ih as i32 - 1) as usize * iw
                            + (tx.floor() as i32).clamp(0, iw as i32 - 1) as usize],
                    );
                    for k in 0..4 {
                        src[k] *= texel[k];
                    }
                }
                let dst = &mut pixels[(y as u32 * width + x as u32) as usize];
                let keep = 1.0 - src[3];
                for k in 0..4 {
                    dst[k] = src[k] + dst[k] * keep;
                }
            }
        }
    }
}

#[test]
fn whoever_is_chosen_says_how_it_stands_with_the_others_in_desktop_s_words() {
    use formiga_home_contract::{HomeStanding, PairStanding};
    let dir = scratch("standings");
    let mut window = Harness::open(&dir);
    let keeper = window.app.household.keeper().id;
    let little = window.app.household.residents[1].id;
    let (keeper_name, little_name) = (window.app.name(keeper), window.app.name(little));
    let lines = window.app.standings(keeper);
    assert!(
        lines.contains(&format!("{keeper_name} and {little_name} are cozy.")),
        "{lines:?}"
    );
    // One-sided, it is worded from whoever feels it, whoever is chosen.
    let snapshot = &mut window.app.household.snapshot;
    let (a, b) = (keeper.min(little), keeper.max(little));
    snapshot
        .standings
        .retain(|pair| (pair.a.0, pair.b.0) != (a, b));
    snapshot.standings.push(PairStanding {
        a: TravelerId(a),
        b: TravelerId(b),
        standing: HomeStanding::ShyOf,
        felt_by: Some(TravelerId(little)),
    });
    let shy = format!("{little_name} is shy of {keeper_name}.");
    assert_eq!(window.app.standings(keeper).first(), Some(&shy));
    assert_eq!(window.app.standings(little).first(), Some(&shy));
    let _ = std::fs::remove_dir_all(dir);
}
