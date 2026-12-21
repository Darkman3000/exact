//! A linked worker drains and completes calls on the session owner thread.
use alloc::{collections::BTreeMap, vec::Vec};
use exact_engine_api::{Call, CallFailure, Calls, Engine, Reply, Ticket, Verdict};
use exact_plan::Value;

use crate::{Capability, CoreEngine, DataPath};

pub type SourceResult = Result<Vec<u8>, CallFailure>;

pub trait SourceSession {
    /// Release calls in issue order, after servicing transport at the host's current time.
    fn take_source_calls(&mut self, now_ms: u64) -> Vec<Call<Capability>>;
    /// Drain revoked tickets. A late reply still goes through capability admission.
    fn take_source_cancels(&mut self) -> Vec<Ticket>;
    fn complete_source(&mut self, cap: &Capability, result: SourceResult, now_ms: u64) -> Verdict;
    fn publish_surface(&mut self, name: &str, json: &str) -> Verdict;
    /// Read the committed root state or derive before handing a call to the host.
    fn source_slot(&self, name: &str) -> Option<&Value>;
}

impl<const EDITS: bool, const ROUTES: bool, const SELECT: u32> SourceSession
    for CoreEngine<true, EDITS, ROUTES, SELECT>
{
    fn take_source_calls(&mut self, _: u64) -> Vec<Call<Capability>> {
        self.take_calls()
    }
    fn take_source_cancels(&mut self) -> Vec<Ticket> {
        self.take_cancelled()
    }
    fn complete_source(&mut self, cap: &Capability, result: SourceResult, _: u64) -> Verdict {
        self.deliver(cap, Reply::Called(result))
    }
    fn publish_surface(&mut self, name: &str, json: &str) -> Verdict {
        self.set_surface_record(name, Some(json))
    }
    fn source_slot(&self, name: &str) -> Option<&Value> {
        let session = self.session.as_ref()?;
        session.slot_by_name(name).or_else(|| session.derive_by_name(name))
    }
}

/// When an HTTP loader owns the mixed cancellation queue, track only the
/// capabilities issued to this provider. Revocations are reported once.
#[derive(Default)]
pub struct IssuedSources(BTreeMap<Ticket, Capability>);

pub struct SourceTurn<'a, E> {
    engine: &'a mut E,
    issued: &'a mut IssuedSources,
    /// A module host has already claimed its calls from this batch.
    ordinary: Option<&'a mut Vec<Call<Capability>>>,
}

impl<E: SourceSession + DataPath> SourceSession for SourceTurn<'_, E> {
    fn take_source_calls(&mut self, now_ms: u64) -> Vec<Call<Capability>> {
        let mut calls = match self.ordinary.as_deref_mut() {
            Some(batch) => core::mem::take(batch),
            None => self.engine.take_source_calls(now_ms),
        };
        calls.retain(|call| self.engine.check_reply_admitted(&call.capability).is_ok());
        for call in &calls {
            self.issued
                .0
                .insert(call.capability.ticket(), call.capability.clone());
        }
        calls
    }

    fn take_source_cancels(&mut self) -> Vec<Ticket> {
        self.issued
            .0
            .extract_if(.., |_, cap| self.engine.check_reply_admitted(cap).is_err())
            .map(|(ticket, _)| ticket)
            .collect()
    }

    fn complete_source(&mut self, cap: &Capability, result: SourceResult, now_ms: u64) -> Verdict {
        if let Err(reason) = self.engine.check_reply_admitted(cap) {
            return reason;
        }
        if !self.issued.0.contains_key(&cap.ticket()) {
            return Verdict::ReplyRefused;
        }
        let verdict = self.engine.complete_source(cap, result, now_ms);
        if self.engine.check_reply_admitted(cap).is_err() {
            self.issued.0.remove(&cap.ticket());
        }
        verdict
    }

    fn publish_surface(&mut self, name: &str, json: &str) -> Verdict {
        self.engine.publish_surface(name, json)
    }
    fn source_slot(&self, name: &str) -> Option<&Value> {
        self.engine.source_slot(name)
    }
}

impl IssuedSources {
    pub fn turn<'a, E>(
        &'a mut self,
        engine: &'a mut E,
        ordinary: Option<&'a mut Vec<Call<Capability>>>,
    ) -> SourceTurn<'a, E> {
        SourceTurn {
            engine,
            issued: self,
            ordinary,
        }
    }
}
