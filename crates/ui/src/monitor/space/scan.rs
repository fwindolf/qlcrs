//! The scanned room around the stage: reading its file, and drawing it without holding up the light.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::component::button::Button;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{StyledExt as _, h_flex, v_flex};
use gpui_kit::*;
use qlcrs_core::{Command, RoomScan};
use qlcrs_language::{heard, tr};
use qlcrs_stage::{Camera, Fit, Scan, ScanPicture, Vector, Wall, stage_size};

use super::Space;
use super::fit::Fitting;
use crate::icons::QlcIcon;
use crate::shared::dialog::tell;
use crate::shared::file::{for_project, pick_file};
use crate::shared::parts::tool;

/// A room in full detail takes long. It waits until the camera stands still for this long.
const STILL: Duration = Duration::from_millis(150);
/// While the camera moves, the room is drawn so small that it takes about as long as this.
const QUICK: Duration = Duration::from_millis(70);
/// How small, as a part of the sides of the picture.
const SMALLEST: f32 = 0.1;
const LARGEST: f32 = 0.6;

/// Everything that a picture of the room depends on, except for its light.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Seen {
    pub fit: Fit,
    pub camera: Camera,
    pub size: [usize; 2],
}

/// What the camera saw of the room.
pub struct RoomPicture {
    pub seen: Seen,
    pub is_fine: bool,
    pub picture: ScanPicture,
    took: Duration,
}

pub struct Room {
    /// The file that `scan` or `problem` is about, or that is being read.
    path: Option<PathBuf>,
    pub scan: Option<Arc<Scan>>,
    problem: Option<String>,
    reading: Option<Task<()>>,
    /// Another file that somebody chose, until it is read.
    opening: Option<Task<()>>,
    pub picture: Option<Arc<RoomPicture>>,
    refining: Option<Task<()>>,
    /// How small a quick picture is.
    part: f32,
    pub fitting: Option<Fitting>,
    /// Whether the picture shows where the surfaces are.
    pub has_edges: bool,
    /// The surface whose row the mouse is on.
    pub marked: Option<String>,
}

impl Default for Room {
    fn default() -> Self {
        Self {
            path: None,
            scan: None,
            problem: None,
            reading: None,
            opening: None,
            picture: None,
            refining: None,
            part: 0.25,
            fitting: None,
            has_edges: false,
            marked: None,
        }
    }
}

impl RoomPicture {
    pub fn sketch(scan: &Scan, seen: Seen, part: f32) -> Self {
        let start = Instant::now();
        let size = seen.size.map(|side| ((side as f32 * part) as usize).max(1));
        let picture = scan.sketch(&seen.fit, &seen.camera, size);
        Self { seen, is_fine: false, picture, took: start.elapsed() }
    }

    fn draw(scan: &Scan, seen: Seen) -> Self {
        let start = Instant::now();
        let picture = scan.draw(&seen.fit, &seen.camera, seen.size);
        Self { seen, is_fine: true, picture, took: start.elapsed() }
    }
}

fn read(path: &Path) -> Result<Scan, String> {
    let file = std::fs::File::open(path).map_err(|error| match error.kind() {
        ErrorKind::NotFound => tr!("The file is not there.").into(),
        _ => error.to_string(),
    })?;
    Scan::read(file)
}

impl Space {
    /// Reads the scan of the show if it is another one now.
    pub(super) fn follow_scan(&mut self, cx: &mut Context<Self>) {
        let folder = self.session.read(cx).now().folder.clone();
        let path = self.show.scan.as_ref().map(|scan| match folder {
            Some(folder) => folder.join(&scan.file),
            None => PathBuf::from(&scan.file),
        });
        if path.is_none() {
            self.end_fitting(cx);
        }
        if path == self.scanned.path || !self.is_shown {
            return;
        }
        self.end_fitting(cx);
        self.scanned = Room { path: path.clone(), ..Room::default() };
        let Some(path) = path else { return };
        let scan = cx.background_spawn(async move { read(&path) });
        self.scanned.reading = Some(cx.spawn(async move |this, cx| {
            let scan = scan.await;
            _ = this.update(cx, |this, cx| {
                match scan {
                    Ok(scan) => this.scanned.scan = Some(Arc::new(scan)),
                    Err(error) => this.scanned.problem = Some(error),
                }
                this.scanned.reading = None;
                this.redraw(cx);
                cx.notify();
            });
        }));
    }

    pub(super) fn choose_scan(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        pick_file(tr!("Open the scan of a room"), window, cx, |this, path, window, cx| {
            let project = this.session.read(cx).version().0;
            let from = path.clone();
            let scan = cx.background_spawn(async move { read(&from) });
            // A file that was chosen before does not count any more.
            this.scanned.opening = Some(cx.spawn_in(window, async move |this, cx| {
                let scan = scan.await;
                _ = this.update_in(cx, |this, window, cx| {
                    this.scanned.opening = None;
                    // It was chosen for a project that may be closed by now.
                    if this.session.read(cx).version().0 == project {
                        this.put_scan(path, scan, window, cx);
                    }
                    cx.notify();
                });
            }));
            cx.notify();
        });
    }

    /// Puts it somewhere around the stage, and asks where it belongs.
    fn put_scan(
        &mut self,
        path: PathBuf,
        scan: Result<Scan, String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let stage = stage_size(&self.show.stage);
        let guessed = scan.and_then(|scan| {
            let fit = Fit::guess(&scan, stage, 0).ok_or_else(|| tr!("It is empty."))?;
            Ok((scan, fit))
        });
        let (scan, fit) = match guessed {
            Ok(guessed) => guessed,
            Err(error) => {
                let name = path.to_string_lossy();
                let title = tr!("This scan cannot be shown");
                return tell(title, vec![name.into_owned(), heard(&error)], window, cx);
            }
        };
        // It may have taken a while.
        if self.is_operating {
            return;
        }
        let file = for_project(&path, self.session.read(cx).now().folder.as_deref());
        self.end_fitting(cx);
        // Somebody moved the file, and the room is still the same.
        let before = self.show.scan.as_ref().and_then(Fit::new);
        let before = before.filter(|_| self.scanned.problem.is_some());
        self.scanned = Room { path: Some(path), scan: Some(Arc::new(scan)), ..Room::default() };
        let scan = before.unwrap_or(fit).scan(file.clone());
        let mut commands = vec![Command::SetScan(Some(scan))];
        if before.is_some() {
            // Another file takes the surfaces with it.
            let surfaces = self.show.surfaces.clone().into_iter();
            commands.extend(surfaces.map(|(name, surface)| Command::PutSurface {
                name,
                scan: file.clone(),
                surface,
            }));
        }
        let were_any = before.is_none() && !self.show.surfaces.is_empty();
        self.edit_room(tr!("Open the scan of a room").into(), commands, cx);
        if were_any {
            let title = tr!("The surfaces of the room were removed");
            tell(title, vec![tr!("They belonged to the other scan.").into()], window, cx);
        }
        match before {
            Some(_) => self.redraw(cx),
            None => self.start_fitting(fit, false, window, cx),
        }
    }

    pub(super) fn set_scan(&mut self, label: &str, scan: Option<RoomScan>, cx: &mut Context<Self>) {
        self.edit_room(label.to_owned(), vec![Command::SetScan(scan)], cx);
    }

    fn edit_room(&mut self, label: String, commands: Vec<Command>, cx: &mut Context<Self>) {
        self.session.update(cx, |session, cx| session.edit(label, commands, cx));
    }

    /// The surfaces of the room as they are around the stage now, whether all are outlined, and which one is pointed at.
    pub(super) fn walls(&self) -> (Vec<Wall>, bool, Option<usize>) {
        let fit = self.fit().filter(|_| self.scanned.scan.is_some());
        let walls = fit.into_iter().flat_map(|fit| {
            self.show
                .surfaces
                .iter()
                .filter_map(move |(name, it)| Some((name, Wall::new(it, &fit)?)))
        });
        let (names, walls): (Vec<_>, Vec<_>) = walls.unzip();
        // Nobody could switch them off during a show.
        let marked = self.scanned.marked.as_ref().filter(|_| !self.is_operating);
        let marked = names.iter().position(|name| Some(*name) == marked);
        (walls, self.scanned.has_edges && !self.is_operating, marked)
    }

    /// How the scan is around the stage now.
    pub(super) fn fit(&self) -> Option<Fit> {
        match &self.scanned.fitting {
            Some(fitting) => Some(fitting.fit()),
            None => Fit::new(self.show.scan.as_ref()?),
        }
    }

    pub(super) fn seen_room(&self, camera: Camera, size: [usize; 2]) -> Option<(Arc<Scan>, Seen)> {
        Some((self.scanned.scan.clone()?, Seen { fit: self.fit()?, camera, size }))
    }

    /// What of the room is under the mouse, in the picture that somebody sees now.
    pub(super) fn place_in_scan(&self, mouse: Point<Pixels>) -> Option<Vector> {
        let (at, sides) = (mouse - self.room.origin, self.sides());
        let picture = &self.scanned.picture.as_ref()?.picture;
        let [width, height] = picture.size.map(|side| side as f32);
        picture.place([f32::from(at.x) / sides[0] * width, f32::from(at.y) / sides[1] * height])
    }

    /// How small the room is drawn until it can be drawn in full.
    pub(super) fn quick_part(&self) -> f32 {
        self.scanned.part
    }

    pub(super) fn keep_room(&mut self, room: Option<Arc<RoomPicture>>, cx: &mut Context<Self>) {
        // The scan may be gone since it was drawn.
        let Some(room) = room.filter(|_| self.scanned.scan.is_some()) else { return };
        if !room.is_fine {
            // Its time grows a little less than its number of pixels.
            let by = (QUICK.as_secs_f32() / room.took.as_secs_f32().max(1e-3)).sqrt();
            let is_new = !self.scanned.picture.as_ref().is_some_and(|it| Arc::ptr_eq(it, &room));
            if is_new {
                let part = self.scanned.part * by.clamp(0.5, 1.5);
                self.scanned.part = part.clamp(SMALLEST, LARGEST);
            }
        }
        self.scanned.picture = Some(room);
        self.refine_room(cx);
    }

    /// Draws the room in full as soon as the camera stands still. The light goes on meanwhile.
    fn refine_room(&mut self, cx: &mut Context<Self>) {
        let is_fine = self.scanned.picture.as_ref().is_none_or(|room| room.is_fine);
        if is_fine || self.scanned.refining.is_some() {
            return;
        }
        self.scanned.refining = Some(cx.spawn(async move |this, cx| {
            loop {
                let now = |this: &mut Self| {
                    let wanted = this.wanted.as_ref()?;
                    let room = this.seen_room(wanted.camera, wanted.size);
                    room.filter(|(_, seen)| wanted.room.as_ref() == Some(seen))
                };
                let Ok(before) = this.update(cx, |this, _| now(this)) else { return };
                cx.background_executor().timer(STILL).await;
                let Ok(after) = this.update(cx, |this, _| now(this)) else { return };
                let Some((scan, seen)) = after else { break };
                if before.is_none_or(|(_, before)| before != seen) {
                    continue;
                }
                let drawn = cx.background_spawn(async move { RoomPicture::draw(&scan, seen) });
                let drawn = drawn.await;
                let is_done = this.update(cx, |this, cx| {
                    let is_wanted = now(this).is_some_and(|(_, now)| now == drawn.seen);
                    if is_wanted {
                        this.scanned.picture = Some(Arc::new(drawn));
                        this.redraw(cx);
                    }
                    is_wanted
                });
                if is_done.unwrap_or(true) {
                    break;
                }
            }
            _ = this.update(cx, |this, _| this.scanned.refining = None);
        }));
    }

    /// Why the room is not there.
    pub(super) fn missing_scan(&self) -> Option<Div> {
        let (file, problem) = (&self.show.scan.as_ref()?.file, self.scanned.problem.as_ref()?);
        let text =
            tr!("The scan {file} cannot be shown: {problem}", file, problem = heard(problem));
        let text = div().id("space-no-scan").test_support().child(text);
        Some(div().absolute().left_0().top_0().p_2().text_sm().text_color(white()).child(text))
    }

    /// What the column says about the room while no fixture is selected.
    pub(super) fn about_scan(&self, cx: &mut Context<Self>) -> Div {
        let lines = v_flex().gap_2();
        let choose = |id: &'static str, label: &'static str, cx: &mut Context<Self>| {
            let button = Button::new(id).label(label);
            button.on_click(cx.listener(|this, _, window, cx| this.choose_scan(window, cx)))
        };
        if self.scanned.opening.is_some() || self.scanned.reading.is_some() {
            return lines.child(tr!("Reading the scan…"));
        }
        let Some(scan) = &self.show.scan else {
            return lines.child(h_flex().child(choose(
                "scan-open",
                tr!("Open a scanned room…"),
                cx,
            )));
        };
        let name = Path::new(&scan.file).file_name().unwrap_or_default().to_string_lossy();
        let whole = SharedString::from(scan.file.clone());
        let name = div().id("scan-name").test_support().truncate().child(name.into_owned());
        let name = name.tooltip(move |window, cx| Tooltip::new(whole.clone()).build(window, cx));
        let fit = self.scanned.scan.is_some().then(|| {
            Button::new("scan-fit").label(tr!("Fit to the stage…")).on_click(cx.listener(
                |this, _, window, cx| {
                    if let Some(fit) = this.fit() {
                        this.start_fitting(fit, true, window, cx);
                    }
                },
            ))
        });
        let remove = Button::new("scan-remove").label(tr!("Remove")).on_click(cx.listener(
            |this, _, _, cx| this.set_scan(tr!("Remove the scan of the room"), None, cx),
        ));
        lines
            .child(div().font_semibold().child(tr!("Scanned room")))
            .child(name)
            .child(h_flex().children(fit))
            .child(
                h_flex().gap_2().child(choose("scan-replace", tr!("Replace…"), cx)).child(remove),
            )
            .children(self.about_surfaces(cx))
    }

    /// The surfaces that the light of the room ends on. Nobody sees them otherwise.
    fn about_surfaces(&self, cx: &mut Context<Self>) -> Option<Div> {
        let surfaces = &self.show.surfaces;
        if surfaces.is_empty() {
            return None;
        }
        let edges = Checkbox::new("surfaces-show")
            .label(tr!("Show outlines"))
            .checked(self.scanned.has_edges)
            .on_change(cx.listener(|this, is_on: &bool, _, cx| {
                this.scanned.has_edges = *is_on;
                this.redraw(cx);
                cx.notify();
            }));
        let rows = surfaces.keys().map(|name| {
            let whole = SharedString::from(name.clone());
            let label = div().id(SharedString::from(format!("surface {name}"))).test_support();
            let label = label.flex_1().min_w_0().truncate().child(whole.clone());
            let label =
                label.tooltip(move |window, cx| Tooltip::new(whole.clone()).build(window, cx));
            let (name, marked) = (name.clone(), name.clone());
            let says = tr!("Remove the surface {name}", name = name);
            let remove = tool(
                SharedString::from(format!("surface-remove {name}")),
                QlcIcon::Remove,
                says.clone(),
                true,
            );
            let remove = remove.on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                // The next one is under the mouse now.
                if event.click_count() > 1 {
                    return;
                }
                let command = Command::RemoveSurface(name.clone());
                this.edit_room(says.to_string(), vec![command], cx);
            }));
            let row = h_flex().id(SharedString::from(format!("surface-row {marked}")));
            row.gap_1().child(label).child(remove).on_hover(cx.listener(
                move |this, is_over: &bool, _, cx| {
                    if *is_over {
                        this.scanned.marked = Some(marked.clone());
                    } else if this.scanned.marked.as_ref() == Some(&marked) {
                        this.scanned.marked = None;
                    }
                    this.redraw(cx);
                },
            ))
        });
        let title = div().font_semibold().child(tr!("Surfaces of the room"));
        Some(v_flex().gap_2().pt_2().child(title).child(edges).child(v_flex().children(rows)))
    }
}
