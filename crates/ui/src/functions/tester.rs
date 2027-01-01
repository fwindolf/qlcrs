//! Tries a function out on stage while it is open in its editor.

use gpui_kit::*;
use qlcrs_core::{FunctionId, LiveAction};

use crate::session::Session;

pub struct Tester {
    session: Entity<Session>,
    function: FunctionId,
    test: Test,
}

/// Whether the function was started here, so that it ends with its editor.
#[derive(Clone, Copy, PartialEq)]
enum Test {
    No,
    /// The engine has not started it yet.
    Asked,
    Runs,
}

impl Tester {
    pub fn new(session: Entity<Session>, function: FunctionId, cx: &mut Context<Self>) -> Self {
        cx.observe(&session, |this, _, cx| this.follow(cx)).detach();
        cx.on_release(|this, cx| {
            if this.test != Test::No {
                this.session.update(cx, |session, cx| {
                    session.act(LiveAction::Stop(this.function), cx);
                });
            }
        })
        .detach();
        Self { session, function, test: Test::No }
    }

    /// A test does not go on into the show. Once it has ended, somebody else decides about the
    /// function.
    fn follow(&mut self, cx: &mut Context<Self>) {
        let session = self.session.read(cx);
        if self.test != Test::No && session.now().live.operating {
            return self.stop(cx);
        }
        self.test = match (self.test, session.is_active(self.function)) {
            (Test::Asked | Test::Runs, true) => Test::Runs,
            (Test::Asked, false) => Test::Asked,
            _ => Test::No,
        };
    }

    /// Whoever started it.
    pub fn is_running(&self, cx: &App) -> bool {
        self.session.read(cx).is_active(self.function)
    }

    pub fn start(&mut self, cx: &mut Context<Self>) {
        self.test = Test::Asked;
        self.act(LiveAction::Start(self.function), cx);
    }

    /// Starts a chaser or sequence at one of its steps.
    pub fn start_at(&mut self, step: usize, cx: &mut Context<Self>) {
        self.test = Test::Asked;
        self.act(LiveAction::StartAt(self.function, step as u32), cx);
    }

    pub fn next_step(&self, cx: &mut Context<Self>) {
        self.act(LiveAction::NextStep(self.function), cx);
    }

    pub fn previous_step(&self, cx: &mut Context<Self>) {
        self.act(LiveAction::PreviousStep(self.function), cx);
    }

    pub fn stop(&mut self, cx: &mut Context<Self>) {
        self.test = Test::No;
        self.act(LiveAction::Stop(self.function), cx);
    }

    fn act(&self, action: LiveAction, cx: &mut Context<Self>) {
        self.session.update(cx, |session, cx| session.act(action, cx));
    }
}
