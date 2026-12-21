use crate::SessionState;
use exact_core_engine::{
    sources::{SourceSession, SourceTurn},
    Capability, DataPath,
};
use exact_engine_api::Engine;

impl<E: SourceSession + DataPath + Engine<Capability = Capability>> SessionState<E> {
    /// Borrow the booted session for one provider turn, then apply its normal
    /// settlement hook only if a result or surface publication advanced it.
    pub fn with_sources<R>(
        &mut self,
        run: impl FnOnce(&mut SourceTurn<'_, E>) -> R,
    ) -> Result<R, String> {
        let loaded = self
            .engine
            .as_mut()
            .ok_or_else(|| Self::boot_error(&self.error))?;
        let before = loaded.next_turn_index();
        #[cfg(feature = "app-modules")]
        let ordinary = self.modules.as_mut().map(|m| &mut m.ordinary);
        #[cfg(not(feature = "app-modules"))]
        let ordinary = None;
        let result = run(&mut self.issued_sources.turn(&mut loaded.engine, ordinary));
        if loaded.next_turn_index() != before {
            self.turns.settle(loaded, self.settle);
        }
        Ok(result)
    }
}
