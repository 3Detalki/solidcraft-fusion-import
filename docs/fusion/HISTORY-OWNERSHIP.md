# Component-scoped history investigation

On the locally supplied multi-component F3D, the flat feature list contains 4,710
features. Following the existing last-reference (owner) reader from each feature
reaches a component of class `E03784ED`: all features have an owner, in 206 groups.
The feature's immediate owner is of class `3A6D1E62`; for example feature 342
has owner 225, and its owner chain ends at component 202. These are object ids,
not offsets or fixed identifiers for other files.

The complete list mixes unrelated components' operations. Seven component-local
lists contain only sketches and extrudes, although the whole file also contains
lofts, sweeps, fillets and patterns. Rejecting every component because the global
list contains these other kinds discards potentially recoverable histories.

Scope selection must follow owner references with cycle detection, not proximity
of object ids or feature names. It must keep the original global order inside
each component and refuse when a feature's ownership cannot be determined.
Unsupported features of a selected component remain refusals. A candidate still
needs the existing solid/placement/parameter verification before acceptance.

This only separates histories. It does not prove new operation layouts, recover
sketch constraints, or establish that reference parameters drive imported solids.

## Source records

The existing parameter decoder reads all 8,620 parameter records of the local
assembly, with zero unread layouts. Only three have no parameter item (user
parameters). Preserve every decoded record with its role and item, plus the
flat feature order and component owner ids, in a namespaced metadata object.
The archive states internal centimetres/radians and `reference_only` explicitly;
it is not a claim of reconstructed constraints or feature dependencies.
