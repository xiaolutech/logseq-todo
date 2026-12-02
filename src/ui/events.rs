use std::rc::Rc;

use gpui::{App, Window};

type Dispatch<E> = dyn Fn(E, &mut Window, &mut App);

#[derive(Clone)]
pub(super) struct EventHandler<E>(Rc<Dispatch<E>>);

impl<E: Clone + 'static> EventHandler<E> {
    pub(super) fn new(dispatch: impl Fn(E, &mut Window, &mut App) + 'static) -> Self {
        Self(Rc::new(dispatch))
    }

    pub(super) fn emit(&self, event: E, window: &mut Window, cx: &mut App) {
        (self.0)(event, window, cx);
    }

    pub(super) fn map<T: Clone + 'static>(
        &self,
        map: impl Fn(T) -> E + 'static,
    ) -> EventHandler<T> {
        let handler = self.clone();
        EventHandler::new(move |event, window, cx| handler.emit(map(event), window, cx))
    }

    pub(super) fn listener<Input>(
        &self,
        event: E,
    ) -> impl Fn(&Input, &mut Window, &mut App) + 'static + use<E, Input> {
        let handler = self.clone();
        move |_, window, cx| handler.emit(event.clone(), window, cx)
    }

    pub(super) fn stopping_listener<Input>(
        &self,
        event: E,
    ) -> impl Fn(&Input, &mut Window, &mut App) + 'static + use<E, Input> {
        let handler = self.clone();
        move |_, window, cx| {
            cx.stop_propagation();
            handler.emit(event.clone(), window, cx);
        }
    }
}
