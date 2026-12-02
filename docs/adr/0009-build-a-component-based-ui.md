# ADR-0009: Build a component-based UI

Status: Accepted
Date: 2026-12-02

## Context

UI layout needs to evolve independently of application workflows, without rebuilding standard controls.

## Decision

Compose the UI from components with cohesive responsibilities and explicit inputs and interaction outputs.

Give state an explicit owner: components may own local UI state, while shared state is coordinated at composition boundaries. Keep application policy and external IO out of presentation components.

Prefer the existing component library for standard controls. Use custom rendering for product-specific semantics and presentation.

## Consequences

Components can be redesigned and reused without depending on the whole application. Explicit interfaces add some plumbing without prescribing a fixed component tree or implementation type.
