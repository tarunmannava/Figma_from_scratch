--------------------------- MODULE crdt_sync ---------------------------
(* Formal specification skeleton for Phase 0 multiplayer CRDT op broadcast.
   Verifies idempotence and eventual convergence across replicas under
   arbitrary message reordering and duplication. *)

EXTENDS Naturals, FiniteSets

CONSTANTS Clients, Ops

VARIABLES
    applied,    \* applied[c] \subseteq Ops: operations applied at client c
    network     \* network \subseteq Ops: in-flight operation pool

Init ==
    /\ applied = [c \in Clients |-> {}]
    /\ network = {}

MintOp(c, op) ==
    /\ op \in Ops
    /\ applied' = [applied EXCEPT ![c] = @ \cup {op}]
    /\ network' = network \cup {op}

DeliverOp(c, op) ==
    /\ op \in network
    /\ applied' = [applied EXCEPT ![c] = @ \cup {op}]
    /\ UNCHANGED network

Next ==
    \/ \E c \in Clients, op \in Ops : MintOp(c, op)
    \/ \E c \in Clients, op \in Ops : DeliverOp(c, op)

TypeOK ==
    /\ \A c \in Clients : applied[c] \subseteq Ops
    /\ network \subseteq Ops

(* Once all network ops are delivered to all clients, states are identical. *)
EventualConvergence ==
    (\A c \in Clients : network \subseteq applied[c]) =>
        (\A c1, c2 \in Clients : applied[c1] = applied[c2])

Spec == Init /\ [][Next]_<<applied, network>>
===========================================================================
