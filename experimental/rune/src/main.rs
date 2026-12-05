#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod icons;

use std::io::Write;
use std::path::{Path, PathBuf};

use rune::color::hex;
use rune::tok::{motion, type_};
use rune::{AppSpec, Color, Cx, El, ScrollSpec, TextEdit, Transition, col, el, icon, row, text};
use rune_kit::{CodeEditor, Kit};
use websmith_core::local;
use websmith_ui::formats::{self, FORMATS};

fn c(value: &str) -> Color {
    hex(value).expect("valid design token")
}

struct Document {
    name: String,
    edit: TextEdit,
    saved: String,
    path: Option<PathBuf>,
}

struct State {
    docs: Vec<Document>,
    active: usize,
    home: bool,
    all: bool,
    query: TextEdit,
    folder: Option<PathBuf>,
    entries: Vec<local::Entry>,
    status: String,
}

impl Default for State {
    fn default() -> Self {
        Self {
            docs: Vec::new(),
            active: 0,
            home: true,
            all: false,
            query: TextEdit::new(""),
            folder: None,
            entries: Vec::new(),
            status: String::new(),
        }
    }
}

fn filename(path: &Path) -> String {
    path.file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .into_owned()
}

impl State {
    fn add(&mut self, name: String, source: String, path: Option<PathBuf>) {
        self.docs.push(Document {
            name,
            edit: TextEdit::new(source.clone()),
            saved: source,
            path,
        });
        self.active = self.docs.len() - 1;
        self.home = false;
        self.status.clear();
    }

    fn create(&mut self, index: usize) {
        let format = &FORMATS[index];
        self.add(
            formats::untitled(format, self.docs.len() + 1),
            format.starter.into(),
            None,
        );
    }

    fn open(&mut self, path: PathBuf) {
        let path = path.canonicalize().unwrap_or(path);
        if let Some(i) = self
            .docs
            .iter()
            .position(|d| d.path.as_ref() == Some(&path))
        {
            self.active = i;
            self.home = false;
            return;
        }
        match local::read_text(&path) {
            Ok(source) => self.add(filename(&path), source, Some(path)),
            Err(error) => self.status = format!("Open failed: {error}"),
        }
    }

    fn browse(&mut self, path: PathBuf) {
        match local::entries(&path) {
            Ok(entries) => {
                self.entries = entries;
                self.folder = Some(path);
                self.status.clear();
            }
            Err(error) => self.status = format!("Folder failed: {error}"),
        }
    }

    fn open_file(&mut self) {
        if let Some(path) = rfd::FileDialog::new().pick_file() {
            self.open(path);
        }
    }

    fn project(&mut self, starter: bool) {
        if let Some(path) = rfd::FileDialog::new().pick_folder() {
            if starter {
                if let Err(error) = local::create_static_site(&path) {
                    self.status = error.to_string();
                    return;
                }
                self.browse(path.clone());
                self.open(path.join("index.html"));
            } else {
                self.browse(path);
            }
        }
    }

    // A migration preview must not overwrite the user's original documents.
    fn save_copy(&mut self) {
        let Some(doc) = self.docs.get(self.active) else {
            return;
        };
        let Some(path) = rfd::FileDialog::new().set_file_name(&doc.name).save_file() else {
            return;
        };
        let result = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .and_then(|mut file| {
                if let Err(error) = file.write_all(doc.edit.text.as_bytes()) {
                    drop(file);
                    let _ = std::fs::remove_file(&path);
                    return Err(error);
                }
                Ok(())
            });
        self.status = match result {
            Ok(()) => format!("Copy saved: {}", filename(&path)),
            Err(error) => format!("Save copy failed: {error}"),
        };
    }
}

fn label(value: impl Into<String>) -> El {
    text(value).font(type_::BODY).color(c("#e4e7ef"))
}

fn muted(value: impl Into<String>) -> El {
    text(value).font(type_::LABEL).color(c("#a3abbd"))
}

fn button(
    key: impl Into<String>,
    title: impl Into<String>,
    active: bool,
    action: impl Fn(&mut State) + 'static,
) -> El {
    let title = title.into();
    row()
        .key(key)
        .role("button")
        .label(title.clone())
        .focusable(true)
        .h(38.0)
        .px(12.0)
        .center_y()
        .radius(7.0)
        .fill(if active { c("#33435c") } else { c("#222730") })
        .hover_fill(c("#364258"))
        .press_scale(0.97)
        .motion(motion::SNAPPY)
        .child(label(title))
        .on_press(action)
}

fn card(
    key: String,
    title: &str,
    detail: String,
    mark: &'static rune::Icon,
    tint: Color,
    action: impl Fn(&mut State) + 'static,
) -> El {
    row()
        .key(key)
        .role("button")
        .label(title.to_owned())
        .focusable(true)
        .grow(1.0)
        .min_w(0.0)
        .h(94.0)
        .padding(16.0)
        .gap(14.0)
        .center_y()
        .radius(10.0)
        .fill(c("#222730"))
        .border(1.0, c("#353d4a"))
        .hover_fill(c("#2e3849"))
        .hover_border(c("#7399d5"))
        .press_scale(0.975)
        .motion(motion::SNAPPY)
        .transition(Transition::opacity())
        .child(icon(mark, 34.0).color(tint))
        .child(
            col()
                .gap(5.0)
                .min_w(0.0)
                .child(label(title))
                .child(muted(detail)),
        )
        .on_press(action)
}

fn format_card(index: usize) -> El {
    let f = &FORMATS[index];
    let (mark, tint) = icons::format(f.extension, f.color);
    card(
        format!("format-{index}"),
        f.name,
        format!(".{}", f.extension),
        mark,
        tint,
        move |s| s.create(index),
    )
}

fn files(s: &State) -> El {
    let mut list = col().gap(5.0);
    if let Some(folder) = &s.folder {
        list = list.child(muted(filename(folder)));
        for entry in &s.entries {
            let path = entry.path.clone();
            let directory = entry.directory;
            let name = filename(&path);
            list = list.child(
                button(format!("path-{}", path.display()), name, false, move |s| {
                    if directory {
                        s.browse(path.clone());
                    } else {
                        s.open(path.clone());
                    }
                })
                .w_full(),
            );
        }
    }
    list
}

fn home(s: &State) -> El {
    let search = rune::text_input(&s.query, type_::BODY)
        .key("format-search")
        .placeholder("Search formats", c("#8792a7"))
        .color(c("#e4e7ef"))
        .caret(c("#e4e7ef"), c("#40587f"))
        .on_edit(|s: &mut State| &mut s.query)
        .w_full();
    let header = row()
        .w_full()
        .center_y()
        .gap(16.0)
        .child(text("New file").font(type_::TITLE).color(c("#f0f2f8")))
        .child(el().grow(1.0))
        .child(
            row()
                .w(240.0)
                .h(40.0)
                .padding(10.0)
                .radius(8.0)
                .border(1.0, c("#394354"))
                .fill(c("#222730"))
                .center_y()
                .child(search),
        );
    let mut content = col()
        .key("home-content")
        .w_full()
        .gap(16.0)
        .padding(28.0)
        .child(header)
        .child(
            row()
                .center_y()
                .child(muted("File formats"))
                .child(el().grow(1.0))
                .child(button(
                    "all-formats",
                    if s.all {
                        "Popular formats"
                    } else {
                        "All formats"
                    },
                    s.all,
                    |s| s.all = !s.all,
                )),
        );
    let indexes: Vec<_> = FORMATS
        .iter()
        .enumerate()
        .filter(|(i, f)| {
            if s.all || !s.query.text.trim().is_empty() {
                formats::matches(f, &s.query.text)
            } else {
                *i < formats::POPULAR
            }
        })
        .map(|(i, _)| i)
        .collect();
    for chunk in indexes.chunks(3) {
        let mut tiles = row().w_full().gap(12.0);
        for &index in chunk {
            tiles = tiles.child(format_card(index));
        }
        for _ in chunk.len()..3 {
            tiles = tiles.child(el().grow(1.0).min_w(0.0));
        }
        content = content.child(tiles);
    }
    if indexes.is_empty() {
        content = content.child(muted("No matching formats"));
    }
    if !s.all && s.query.text.trim().is_empty() {
        content = content.child(text("New project").font(type_::TITLE).color(c("#e4e7ef")));
        content = content.child(
            row()
                .w_full()
                .gap(12.0)
                .child(card(
                    "static-project".into(),
                    "Static website",
                    "HTML, CSS and JavaScript".into(),
                    &icons::CODE,
                    c("#8eaeef"),
                    |s| s.project(true),
                ))
                .child(card(
                    "empty-project".into(),
                    "Open folder",
                    "Local project".into(),
                    &icons::FOLDER,
                    c("#8eaeef"),
                    |s| s.project(false),
                )),
        );
    }
    content
}

fn editor(s: &State) -> El {
    let k = Kit::neutral(true);
    let doc = &s.docs[s.active];
    let syntax = formats::for_filename(&doc.name).map_or("text", |f| f.syntax);
    let mut tabs = row().w_full().gap(6.0);
    for (i, d) in s.docs.iter().enumerate() {
        let dirty = d.edit.text != d.saved;
        tabs = tabs.child(button(
            format!("tab-{i}"),
            format!("{}{}", d.name, if dirty { " *" } else { "" }),
            s.active == i,
            move |s| s.active = i,
        ));
    }
    col()
        .key("editor")
        .w_full()
        .h_full()
        .gap(8.0)
        .padding(16.0)
        .child(tabs)
        .child(
            CodeEditor::new(&doc.edit)
                .language(syntax)
                .height(580.0)
                .plain()
                .scroll_bar(true)
                .auto_close_pairs(true)
                .on_edit(|s: &mut State| &mut s.docs[s.active].edit)
                .build(&k)
                .key(format!("source-{}", s.active))
                .grow(1.0)
                .min_h(0.0),
        )
        .child(
            row()
                .w_full()
                .center_y()
                .gap(12.0)
                .child(muted(doc.name.clone()))
                .child(el().grow(1.0))
                .child(button("save-copy", "Save copy", false, State::save_copy)),
        )
}

fn view(s: &State, _: &mut Cx<State>) -> El {
    let mut sidebar = col()
        .w(218.0)
        .h_full()
        .gap(8.0)
        .padding(16.0)
        .fill(c("#1c2029"))
        .child(
            row()
                .gap(10.0)
                .center_y()
                .child(icon(&icons::BRAND, 30.0).color(c("#9abaff")))
                .child(text("Websmith").font(type_::TITLE).color(c("#eef0fa"))),
        )
        .child(el().h(16.0))
        .child(button("new-file", "New file", s.home, |s| s.home = true))
        .child(button("open-file", "Open file", false, State::open_file))
        .child(button("open-project", "Open project", false, |s| {
            s.project(false)
        }));
    if !s.docs.is_empty() {
        sidebar = sidebar.child(button("resume", "Editor", !s.home, |s| s.home = false));
    }
    sidebar = sidebar.child(files(s).grow(1.0).min_h(0.0).scroll(ScrollSpec::default()));
    let page = if s.home || s.docs.is_empty() {
        home(s).scroll(ScrollSpec::default())
    } else {
        editor(s)
    };
    let mut main = col()
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .fill(c("#171a21"))
        .child(page.grow(1.0).min_h(0.0));
    if !s.status.is_empty() {
        main = main.child(row().padding(12.0).child(muted(s.status.clone())));
    }
    row()
        .w_full()
        .h_full()
        .fill(c("#171a21"))
        .child(sidebar)
        .child(main)
}

fn main() {
    rune::run(AppSpec::<State> {
        min_size: Some((950.0, 650.0)),
        scenes: &[("editor", |s| s.create(0)), ("formats", |s| s.all = true)],
        ..AppSpec::new(
            "Websmith Rune Preview",
            (1320.0, 850.0),
            State::default,
            view,
        )
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_tiles_create_real_documents_and_keep_previous_edits() {
        let mut s = State::default();
        s.create(0);
        assert_eq!(s.docs[0].name, "Untitled-1.html");
        s.docs[0].edit.insert("<!-- test -->");
        s.create(1);
        assert_eq!(s.docs.len(), 2);
        assert!(s.docs[0].edit.text.contains("<!-- test -->"));
        assert_eq!(s.docs[1].name, "Untitled-2.css");
    }

    #[test]
    fn clicking_html_opens_the_editor() {
        let mut rt = rune::Runtime::new(
            State::default(),
            view,
            (1320.0, 850.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        let (x, y) = rt.find("format-0").unwrap();
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(1.0 / 60.0);
        assert!(!rt.state.home);
        assert_eq!(rt.state.docs[0].name, "Untitled-1.html");
    }
}
