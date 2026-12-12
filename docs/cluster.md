# What a cluster is

Status: **draft for review** (issue #400, with #428, #430, #359). Nothing here
is built. Lines marked *proposed* are mine; everything else is decided, with
the issue it is recorded on.

## 1. In one paragraph

Several pipeOS boxes on one network that an Owner has joined together are a
cluster. Every box in it is equal: none is in charge. The boxes share two
things: the list of members, and the authority that signs for the name
`pipeos.local` (section 8). Each box keeps its own users, jobs, secrets,
settings and files. One address, `pipeos.local`, is answered by one box at a
time, and by another when that box goes down. A box by itself is a cluster of
one and runs the same code; nothing on its pages mentions clusters.

## 2. What is shared and what is not

| | Shared by every member | Stays on its own box |
|---|---|---|
| The member list | yes | |
| The cluster authority for `pipeos.local` | yes; its key is kept in each member's vault | |
| Users and passwords | | yes, unless an Owner copies an account (#430) |
| Jobs, schedules, results, the review queue | | yes |
| Secrets | | yes, unless an Owner shares one with chosen boxes, as today |
| Settings, add-ons, the assistant sign-in, pipe | | yes |
| Files and the storage share | | yes; other boxes can see an index (#220) |
| Backups | | yes; another box may be the place a backup is kept (#433) |

A box that dies takes its jobs and files with it. The cluster keeps the
address alive; backup keeps the work alive (#433).

## 3. Identity and trust

- Each box has an id it never loses, from its hardware, and a name its Owner
  gives it. Both are carried from the current version.
- Each box has its own certificate authority, made at setup. That authority
  is the box's identity in a cluster. Boxes talk to each other over mutual
  TLS, each checking the other against the member list. This is the current
  version's mechanism (`web/cluster.py`) and is carried.
- **A box is never a person.** A box's certificate lets it ask another box
  for the things in section 6 and nothing else. It is never treated as an
  Owner session. The current version treats a member's certificate as a
  signed-in administrator; that is not carried (#391).

## 4. The member list

One record per box:

| Field | Meaning |
|---|---|
| id | the box's permanent id |
| name | the name its Owner gave it |
| authority | the fingerprints of the box's certificate authority, one for its Ed25519 certificates and one for its ML-DSA-87 certificates (`docs/core.md` section 9) |
| joined | the box's place in the join order: 1 for the box the cluster started on, then 2, 3, … |
| removed | set when an Owner removes the box; the record is kept so the removal cannot be undone by an old copy of the list |

Rules:

- Only an Owner, signed in on a member, changes the list: add, remove, rename.
- A change is sent at once to every member that is up. A member that was down
  takes the list from any member when it comes back.
- Two copies of the list are merged record by record. A record
  present in either copy is kept; "removed" wins over "not removed"; the
  place in the join order never changes once given. If two boxes are added at
  the same moment on two halves of a split network and get the same place,
  the lower id goes first. No box's copy is the master.
- A box that finds itself marked removed becomes a cluster of one, keeps its
  own data, and tells its Owner.
- A box that stops answering stays in the list, shown as not answering, until
  it returns or an Owner removes it. Nothing expires by itself.

## 5. Joining and leaving

Three ways in. In none of them does a password cross between boxes (#359).

1. **Installed by a member** (#431). The Owner opens "add a machine" on a
   member; the member installs the blank machine and hands it a membership
   made for it during the install. The new box arrives joined.
2. **A new box during its setup** (#398). Setup sees a cluster on the network
   and offers to join it. The new box shows a short code; an Owner
   signed in on a member sees the waiting box and types the code. That proves
   to each box that the other is the one the Owner means.
3. **A box already in use.** The same code exchange, with an Owner signed in
   on both.

Leaving: an Owner removes a box from any member. The others stop accepting
its certificate at once. Accounts and secrets that were copied to it from
other boxes are listed for the Owner, since a box that has been taken away
still holds them (#430).

## 6. What one box may ask another

Read only, and only these:

- its health verdict, version and whether an update is under way;
- for the cluster page (#429): its jobs and next runs, what is waiting for
  review, its notices;
- for the file index (#220): the names and sizes of its files, never their
  contents;
- the member list.

What a person sees of this on the cluster page is limited by that person's
role on the box the data came from. Doing anything on another box (approving
a result, running a job, changing a setting) happens on that box's own
dashboard, signed in there.

The exceptions, each started by an Owner and recorded on both boxes: copying
an account (#430), sharing a secret, keeping a backup on another box (#433),
and the member list itself.

## 7. The name `pipeos.local` (#428)

- One member answers the name. Each box also answers its own name always.
- The holder is decided by join order among the boxes that are up. **The
  holder keeps the name until it goes down**; a box earlier in the order that
  comes back waits its turn.
- The holder says so to the other members every few
  seconds over the same mutual-TLS link. When a member has not heard from the
  holder for a set time, the earliest box in the join order that is up takes
  the name and announces it on the network. Before a planned restart or an
  update, the holder hands the name on first (#432).
- If the network splits, each half ends up with a holder. Nothing is shared
  beyond the member list, so both halves keep working; when the network
  heals, the later holder gives the name up.
- A box that has not joined never answers `pipeos.local` while a cluster on
  the same network does.
- **The target is under one minute** from the holder going down to the name
  answering again from another box. How long a phone or laptop keeps the old
  address is outside the box's control and is to be measured with real
  devices; the timeouts are set from that measurement.

## 8. Signing in across boxes (#430)

- Accounts belong to a box. An Owner can copy a chosen account to chosen
  boxes in one action and remove it from all of them.
- Two Owners at most, per box.
- When the name moves, a person is talking to a different box. If their
  account was copied there, they sign in again; if not, the page says which
  box they were on and links to it by its own name.
- **Members sign each other for the name.** At join, an existing member's
  authority signs the new box's certificate for `pipeos.local`. A device that
  has trusted the cluster once then trusts whichever box holds the name, and
  the browser shows no warning when it moves. Each box's certificate for its
  own name stays signed by its own authority, and that authority's key never
  leaves the box.
- **The authority a device trusts is the cluster's**, made on the first box
  at setup. Its key is handed to each member at join, over the mutual-TLS
  link, and kept in that member's vault. Any member can then sign for a new
  one, and losing any box loses nothing. This key is the one secret members
  share, a stated exception to "only the member list is shared".
- **Removing a box replaces the cluster authority**, since the removed box
  still holds the old key. The remaining boxes make a new one and get new
  certificates for the name by themselves. Each person's device is asked to
  trust the new authority the next time it visits.
- **Replacing a box that died is a removal too** (#433), so it also
  replaces the authority, and every device is asked to trust again after an
  ordinary hardware failure. That cost is accepted knowingly (Sam,
  2026-12-11). The page that removes a box says so before the Owner
  confirms.

## 9. Versions and updates (#432)

- Boxes one version apart work together fully. The member list and the
  questions in section 6 carry a format number so that a box can tell.
- A cluster updates one box at a time, each only when the others are up and
  healthy. No box directs the order; each checks the member list before it
  goes, as in the current version.
- The verdict that keeps or rejects an update on a box is that box's own.

## 10. Size

Designed and tested for up to four boxes on one network, as the
current version is, and shown as a list. More may work and is not promised.

## 11. From the current version

| | |
|---|---|
| Carried (as behaviour; the code is rewritten in Rust, `docs/core.md` section 8) | No head box; one cluster per box; nothing copied by itself; services and files per box; a box's own certificate authority as its identity; mutual TLS between members; discovery on the local network; one update at a time. |
| Changed | One box answers `pipeos.local`, where every box did. A box's certificate is not an administrator. The member list has an order and keeps removals. Joining uses a code, not a password. Clustering is in the core, not something added. |
| Dropped | Machine roles as part of the core (#214, later). Placing agents on other boxes. Toggling services on several boxes from one page. |

## 12. Decided (2026-12-10)

Sam accepted these for now; any of them can be overturned in review.

1. **Joining by code** (section 5). A short code shown on the new box and
   typed on a member. No QR code in the first release.
2. **Size** (section 10). Four boxes is the number promised.
3. **Merging the list** (section 4). A removal always wins, so a box removed
   by mistake has to be joined again.
4. **Left out of the first release** (section 11). Running a job on another
   box from one page, and switching a service on several boxes at once.

## 13. Decided (2026-12-11)

Sam, by answering questions.

1. **The takeover mechanism in section 7 is accepted**, with a target of
   under one minute, to be measured with real phones and laptops (#428).
2. **Members sign each other's certificate for `pipeos.local`** (section 8,
   #430). Not chosen: one trust file listing every member's authority, and a
   key for the name copied to every member.
3. **Cluster join trust (#359) is in the first release.**
4. **Clustering is built last** of the four parts of the first release:
   updates, then the core, then the first hour, then clustering.
5. **A cluster authority signs for the name** (section 8, #430). Made at
   first setup, its key held in every member's vault. Not chosen: the first
   box's own authority, and every member signing every other.
6. **A box whose TPM is off does not finish setup** (`docs/core.md` section
   8), so every member can hold that key sealed.
7. **Removing a box replaces the cluster authority** (section 8). Not
   chosen: asking the Owner whether the box was lost or only retired, and
   keeping the authority after telling the removed box to erase its copy.
8. **Two certificates per box**, Ed25519 and ML-DSA-87, both recorded in the
   member list (section 4). The key exchange between boxes is P-384 with
   ML-KEM-1024.
