//! Dispatch for OS file drag-and-drop events to the hovered element.

use crate::events::{Event, EventKind};
use crate::tree::NodeId;
use crate::ui::Ui;
use mara_types::{DataDropEvent, DragData, DragResult, FileDropEvent, Point};
use std::path::PathBuf;

impl Ui {
    /// Routes a window file-drop event to the element under the pointer.
    pub(crate) fn file_drop(&mut self, ev: FileDropEvent) -> bool {
        match ev {
            FileDropEvent::Enter { position, paths } => self.file_drop_enter(position, paths),
            FileDropEvent::Over { position } => self.file_drop_over(position),
            FileDropEvent::Leave => self.file_drop_leave(),
            FileDropEvent::Drop { position, paths } => self.file_drop_finish(position, paths),
        }
    }

    fn file_drop_enter(&mut self, position: Point, paths: Vec<PathBuf>) -> bool {
        let target = self.display.hit(position);
        let new_path = target.map(|id| self.tree.path_to(id)).unwrap_or_default();
        let old_path = std::mem::replace(&mut self.input.file_hover, new_path.clone());
        let mut handled = false;
        let payload = FileDropEvent::Enter { position, paths };
        for &node in old_path.iter().rev() {
            if !new_path.contains(&node) {
                let mut e = Event {
                    position,
                    ..Event::default()
                };
                self.notify(node, EventKind::FileDropLeave, &mut e);
            }
        }
        if let Some(target) = target {
            let mut e = Event {
                position,
                file_drop: Some(payload),
                ..Event::default()
            };
            handled |= self.dispatch(target, EventKind::FileDropEnter, &mut e).ran;
        }
        handled
    }

    fn file_drop_over(&mut self, position: Point) -> bool {
        let target = self.display.hit(position);
        let new_path = target.map(|id| self.tree.path_to(id)).unwrap_or_default();
        let old_path = std::mem::replace(&mut self.input.file_hover, new_path.clone());
        let mut handled = false;
        for &node in old_path.iter().rev() {
            if !new_path.contains(&node) {
                let mut e = Event {
                    position,
                    ..Event::default()
                };
                self.notify(node, EventKind::FileDropLeave, &mut e);
            }
        }
        if let Some(target) = target {
            if !old_path.contains(&target) {
                let mut enter = Event {
                    position,
                    file_drop: Some(FileDropEvent::Enter {
                        position,
                        paths: Vec::new(),
                    }),
                    ..Event::default()
                };
                handled |= self
                    .dispatch(target, EventKind::FileDropEnter, &mut enter)
                    .ran;
            }
            let mut over = Event {
                position,
                file_drop: Some(FileDropEvent::Over { position }),
                ..Event::default()
            };
            handled |= self
                .dispatch(target, EventKind::FileDropOver, &mut over)
                .ran;
        }
        handled
    }

    fn file_drop_leave(&mut self) -> bool {
        let old: Vec<NodeId> = std::mem::take(&mut self.input.file_hover);
        let had_hover = !old.is_empty();
        for node in old.into_iter().rev() {
            let mut e = Event {
                file_drop: Some(FileDropEvent::Leave),
                ..Event::default()
            };
            self.notify(node, EventKind::FileDropLeave, &mut e);
        }
        had_hover
    }

    fn file_drop_finish(&mut self, position: Point, paths: Vec<PathBuf>) -> bool {
        let target = self.display.hit(position);
        let mut handled = false;
        if let Some(target) = target {
            let mut e = Event {
                position,
                file_drop: Some(FileDropEvent::Drop { position, paths }),
                ..Event::default()
            };
            handled |= self.dispatch(target, EventKind::FileDrop, &mut e).ran;
        }
        handled |= self.file_drop_leave();
        handled
    }

    /// Routes an intra-app or OS data-drop event to the element under the pointer.
    pub(crate) fn data_drop(&mut self, ev: DataDropEvent) -> bool {
        match ev {
            DataDropEvent::Enter { position, data } => self.data_drop_enter(position, data),
            DataDropEvent::Over { position } => self.data_drop_over(position),
            DataDropEvent::Leave => self.data_drop_leave(),
            DataDropEvent::Drop { position, data } => self.data_drop_finish(position, data),
        }
    }

    /// Notifies the element that started an outgoing drag when it ends.
    pub(crate) fn drag_ended(&mut self, result: DragResult) -> bool {
        // The system took the pointer for the drag, so the press that started
        // it never sees a release.
        self.cancel_pointer(None);
        let Some(source) = self.input.drag_source.take() else {
            return false;
        };
        let mut e = Event {
            drag_result: Some(result),
            ..Event::default()
        };
        self.notify(source, EventKind::DragEnd, &mut e);
        true
    }

    fn data_drop_enter(&mut self, position: Point, data: DragData) -> bool {
        let target = self.display.hit(position);
        let new_path = target.map(|id| self.tree.path_to(id)).unwrap_or_default();
        let old_path = std::mem::replace(&mut self.input.data_hover, new_path.clone());
        let mut handled = false;
        for &node in old_path.iter().rev() {
            if !new_path.contains(&node) {
                let mut e = Event {
                    position,
                    ..Event::default()
                };
                self.notify(node, EventKind::DataDropLeave, &mut e);
            }
        }
        if let Some(target) = target {
            let mut e = Event {
                position,
                data_drop: Some(DataDropEvent::Enter { position, data }),
                ..Event::default()
            };
            handled |= self.dispatch(target, EventKind::DataDropEnter, &mut e).ran;
        }
        handled
    }

    fn data_drop_over(&mut self, position: Point) -> bool {
        let target = self.display.hit(position);
        let new_path = target.map(|id| self.tree.path_to(id)).unwrap_or_default();
        let old_path = std::mem::replace(&mut self.input.data_hover, new_path.clone());
        let mut handled = false;
        for &node in old_path.iter().rev() {
            if !new_path.contains(&node) {
                let mut e = Event {
                    position,
                    ..Event::default()
                };
                self.notify(node, EventKind::DataDropLeave, &mut e);
            }
        }
        if let Some(target) = target {
            let mut over = Event {
                position,
                data_drop: Some(DataDropEvent::Over { position }),
                ..Event::default()
            };
            handled |= self
                .dispatch(target, EventKind::DataDropOver, &mut over)
                .ran;
        }
        handled
    }

    fn data_drop_leave(&mut self) -> bool {
        let old: Vec<NodeId> = std::mem::take(&mut self.input.data_hover);
        let had_hover = !old.is_empty();
        for node in old.into_iter().rev() {
            let mut e = Event {
                data_drop: Some(DataDropEvent::Leave),
                ..Event::default()
            };
            self.notify(node, EventKind::DataDropLeave, &mut e);
        }
        had_hover
    }

    fn data_drop_finish(&mut self, position: Point, data: DragData) -> bool {
        let target = self.display.hit(position);
        let mut handled = false;
        if let Some(target) = target {
            let mut e = Event {
                position,
                data_drop: Some(DataDropEvent::Drop { position, data }),
                ..Event::default()
            };
            handled |= self.dispatch(target, EventKind::DataDrop, &mut e).ran;
        }
        handled |= self.data_drop_leave();
        handled
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::element::Interactive;
    use crate::style::Styled;
    use crate::ui::UiConfig;
    use crate::views::row;
    use mara_scene::host::WindowContent;
    use mara_types::{Size, WindowEvent};
    use std::cell::RefCell;
    use std::rc::Rc;
    use std::time::Instant;

    #[test]
    fn file_drop_events_reach_hovered_element() {
        let log = Rc::new(RefCell::new(Vec::<String>::new()));
        let l1 = log.clone();
        let l2 = log.clone();
        let l3 = log.clone();
        let l4 = log.clone();
        let mut ui = Ui::new(
            move |_cx| {
                row()
                    .width(200.0)
                    .height(100.0)
                    .on_file_drop_enter(move |e| {
                        l1.borrow_mut()
                            .push(format!("enter:{}", e.file_paths().len()));
                    })
                    .on_file_drop_over(move |_| {
                        l2.borrow_mut().push("over".into());
                    })
                    .on_file_drop_leave(move |_| {
                        l3.borrow_mut().push("leave".into());
                    })
                    .on_file_drop(move |e| {
                        let name = e
                            .first_file_path()
                            .and_then(|p| p.file_name())
                            .and_then(|n| n.to_str())
                            .unwrap_or("");
                        l4.borrow_mut().push(format!("drop:{name}"));
                    })
            },
            UiConfig {
                size: Size::new(300.0, 200.0),
                system_fonts: false,
                ..UiConfig::default()
            },
        );
        let _ = ui.frame(Instant::now());

        let file = PathBuf::from("/tmp/notes.md");
        ui.handle(WindowEvent::FileDrop(FileDropEvent::Enter {
            position: Point::new(50.0, 50.0),
            paths: vec![file.clone()],
        }));
        ui.handle(WindowEvent::FileDrop(FileDropEvent::Over {
            position: Point::new(60.0, 50.0),
        }));
        ui.handle(WindowEvent::FileDrop(FileDropEvent::Over {
            position: Point::new(250.0, 50.0),
        }));
        ui.handle(WindowEvent::FileDrop(FileDropEvent::Drop {
            position: Point::new(50.0, 50.0),
            paths: vec![file],
        }));

        assert_eq!(
            *log.borrow(),
            vec!["enter:1", "over", "leave", "drop:notes.md"]
        );
    }

    #[test]
    fn start_drag_queues_request_and_data_drop_routes_to_target() {
        use mara_scene::host::HostRequest;
        use mara_types::{DragRequest, SharedStr};

        let log = Rc::new(RefCell::new(Vec::<String>::new()));
        let l_drop = log.clone();
        let l_end = log.clone();
        let mut ui = Ui::new(
            move |_cx| {
                row()
                    .width(200.0)
                    .height(100.0)
                    .on_pointer_down(|e| {
                        e.start_drag(DragRequest::text("dragged note"));
                    })
                    .on_drag_end(move |e| {
                        l_end
                            .borrow_mut()
                            .push(format!("end:{:?}", e.drag_result()));
                    })
                    .on_data_drop(move |e| {
                        if let Some(DragData::Text(t)) = e.drag_data() {
                            l_drop.borrow_mut().push(format!("drop:{t}"));
                        }
                    })
            },
            UiConfig {
                size: Size::new(300.0, 200.0),
                system_fonts: false,
                ..UiConfig::default()
            },
        );
        let _ = ui.frame(Instant::now());
        ui.handle(WindowEvent::Pointer(mara_types::PointerEvent::new(
            mara_types::PointerId(0),
            mara_types::PointerEventKind::Down(mara_types::PointerButton::Primary),
            mara_types::PointerType::Mouse,
            Point::new(40.0, 40.0),
            mara_types::Modifiers::NONE,
        )));
        let reqs = ui.take_requests();
        assert!(reqs.iter().any(|r| matches!(r, HostRequest::StartDrag(_))));

        ui.handle(WindowEvent::DataDrop(DataDropEvent::Drop {
            position: Point::new(40.0, 40.0),
            data: DragData::Text(SharedStr::from("hello")),
        }));
        ui.handle(WindowEvent::DragEnded(DragResult::Completed));
        assert_eq!(*log.borrow(), vec!["drop:hello", "end:Some(Completed)"]);
    }

    #[test]
    fn a_finished_drag_lets_go_of_the_press() {
        let log = Rc::new(RefCell::new(Vec::<&str>::new()));
        let (cancelled, clicked) = (log.clone(), log.clone());
        let mut ui = Ui::new(
            move |_cx| {
                row()
                    .width(200.0)
                    .height(100.0)
                    .on_pointer_down(|e| {
                        e.capture_pointer();
                        e.start_drag(mara_types::DragRequest::text("x"));
                    })
                    .on_pointer_cancel(move |_| cancelled.borrow_mut().push("cancel"))
                    .on_click(move || clicked.borrow_mut().push("click"))
            },
            UiConfig {
                size: Size::new(300.0, 200.0),
                system_fonts: false,
                ..UiConfig::default()
            },
        );
        let _ = ui.frame(Instant::now());
        ui.handle(WindowEvent::Pointer(mara_types::PointerEvent::new(
            mara_types::PointerId(0),
            mara_types::PointerEventKind::Down(mara_types::PointerButton::Primary),
            mara_types::PointerType::Mouse,
            Point::new(40.0, 40.0),
            mara_types::Modifiers::NONE,
        )));
        ui.handle(WindowEvent::DragEnded(DragResult::Cancelled));
        assert_eq!(*log.borrow(), vec!["cancel"]);
    }
}
