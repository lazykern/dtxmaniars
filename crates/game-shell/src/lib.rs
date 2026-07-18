//! game-shell — AppState machine + Performance state wiring + transitions.
//!
//! ADR-0014: 300ms OutQuint screen fades via `TransitionRequest`.

use bevy::prelude::*;

pub mod navigation;
pub mod score_store;
pub mod states;

mod performance;
mod transition;

pub use navigation::{
    InputSource, LastIntentionalInputSource, LiveVerb, MidiConnected, MouseIntent, NavAction,
    NavContext, NavContextStack, NavRouterSet, NavStackRefineSet, PromptSourcePreference,
    PromptSourceSyncSet, SystemVerb,
};
pub use score_store::ScoreStoreResource;
pub use states::{
    AppState, CompletedRunContext, CustomizeTab, EGameMode, EditorReturnTo, EditorSession,
    PauseState, PendingCustomizeTab, PracticeIntent, PracticeOrigin, PracticePreRoll,
    PracticeReason, PracticeRecommendation, PracticeRequest, PracticeSeed, ResultReturnState,
    RunKind, RunModifiers, SelectedDifficulty, SelectedSong, StageEntity, despawn_stage,
};
pub use transition::{TransitionRequest, request_transition};

/// Root plugin. Registers AppState + transitions + Performance wiring.
pub struct GameShellPlugin;

impl Plugin for GameShellPlugin {
    fn build(&self, app: &mut App) {
        app.init_state::<AppState>()
            .init_state::<PauseState>()
            .init_resource::<states::PracticeIntent>()
            .init_resource::<states::ResultReturnState>()
            .init_resource::<states::CompletedRunContext>()
            .init_resource::<states::SelectedDifficulty>()
            .init_resource::<states::EditorSession>()
            .init_resource::<states::EditorReturnTo>()
            .init_resource::<states::PendingCustomizeTab>()
            .init_resource::<states::SelectedSong>()
            .add_plugins((
                dtx_ui::plugin,
                navigation::plugin,
                transition::plugin,
                performance::plugin,
            ));
    }
}
