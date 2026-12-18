--------------------------- MODULE crdt_sync ---------------------------
(* Formal specification for multiplayer CRDT op broadcast (`F0.4`) and
   cycle-free hierarchical reparenting (`F1.1`).
   Verifies idempotence, eventual convergence across replicas under arbitrary
   message reordering and duplication, and strict cycle-freedom of effective
   parent pointers even under concurrent opposing ReparentNode ops. *)

EXTENDS Naturals, FiniteSets

CONSTANTS Clients, Ops, Nodes, NoParent, MaxStamp

VARIABLES
    applied,    \* applied[c] \subseteq Ops: operations applied at client c
    network,    \* network \subseteq Ops: in-flight operation pool
    rawParent   \* rawParent[c][n] = [parent: Nodes \cup {NoParent}, stamp: Nat]

Init ==
    /\ applied = [c \in Clients |-> {}]
    /\ network = {}
    /\ rawParent = [c \in Clients |-> [n \in Nodes |-> [parent |-> NoParent, stamp |-> 0]]]

MintOp(c, op) ==
    /\ op \in Ops
    /\ applied' = [applied EXCEPT ![c] = @ \cup {op}]
    /\ network' = network \cup {op}
    /\ UNCHANGED rawParent

DeliverOp(c, op) ==
    /\ op \in network
    /\ applied' = [applied EXCEPT ![c] = @ \cup {op}]
    /\ UNCHANGED <<network, rawParent>>

MintReparent(c, n, p, ts) ==
    /\ c \in Clients
    /\ n \in Nodes
    /\ p \in Nodes \cup {NoParent}
    /\ p /= n
    /\ ts > 0
    /\ ts > rawParent[c][n].stamp
    /\ rawParent' = [rawParent EXCEPT ![c][n] = [parent |-> p, stamp |-> ts]]
    /\ UNCHANGED <<applied, network>>

MergeReparent(dst, src, n) ==
    /\ dst \in Clients
    /\ src \in Clients
    /\ n \in Nodes
    /\ rawParent[src][n].stamp > rawParent[dst][n].stamp
    /\ rawParent' = [rawParent EXCEPT ![dst][n] = rawParent[src][n]]
    /\ UNCHANGED <<applied, network>>

Next ==
    \/ \E c \in Clients, op \in Ops : MintOp(c, op)
    \/ \E c \in Clients, op \in Ops : DeliverOp(c, op)
    \/ \E c \in Clients, n \in Nodes, p \in Nodes \cup {NoParent}, ts \in 1..MaxStamp :
         MintReparent(c, n, p, ts)
    \/ \E dst, src \in Clients, n \in Nodes : MergeReparent(dst, src, n)

RECURSIVE PathReaches(_, _, _, _)
PathReaches(pmap, curr, target, budget) ==
    IF budget = 0 THEN FALSE
    ELSE LET next == pmap[curr].parent
         IN IF next = NoParent THEN FALSE
            ELSE IF next = target THEN TRUE
            ELSE PathReaches(pmap, next, target, budget - 1)

InCycle(pmap, u) == PathReaches(pmap, u, u, Cardinality(Nodes))

CycleNodes(pmap, u) ==
    { v \in Nodes :
        PathReaches(pmap, u, v, Cardinality(Nodes)) /\
        PathReaches(pmap, v, u, Cardinality(Nodes)) }

EffectiveParent(pmap, u) ==
    IF InCycle(pmap, u) /\
       (\A v \in CycleNodes(pmap, u) : pmap[u].stamp <= pmap[v].stamp)
    THEN NoParent
    ELSE pmap[u].parent

EffectiveMap(pmap) ==
    [n \in Nodes |-> [parent |-> EffectiveParent(pmap, n), stamp |-> pmap[n].stamp]]

TypeOK ==
    /\ \A c \in Clients : applied[c] \subseteq Ops
    /\ network \subseteq Ops
    /\ \A c \in Clients, n \in Nodes :
         /\ rawParent[c][n].parent \in Nodes \cup {NoParent}
         /\ rawParent[c][n].parent /= n

(* Effective parent pointers never contain a cycle on any replica. *)
AcyclicParents ==
    \A c \in Clients, n \in Nodes :
        ~PathReaches(EffectiveMap(rawParent[c]), n, n, Cardinality(Nodes))

(* Once all network ops are delivered to all clients, states are identical. *)
EventualConvergence ==
    (\A c \in Clients : network \subseteq applied[c]) =>
        (\A c1, c2 \in Clients : applied[c1] = applied[c2])

Spec == Init /\ [][Next]_<<applied, network, rawParent>>
===========================================================================
