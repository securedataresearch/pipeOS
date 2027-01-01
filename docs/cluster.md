# What a cluster is

Status: **accepted** on 2026-12-24 (#359; before that #400, #428 and #430).
After W27 come the short code of section 5, and clearing the records of
removed boxes (#551). Built: sections 3, 4 and 7, the one click of section 5,
and from section 6 the member list, the version, the health verdict, the
count, and the jobs, waiting reviews, notices and file names, each as much as
a person's role allows. The rules are in `crates/cluster`, the keys and the
list are kept by `pipeosd` (`membership.rs`), and what goes over the network
is in `crates/pipeos/src/boxes`. `scripts/check-cluster`,
`scripts/check-cluster-work` and `scripts/check-cluster-back` run such boxes.
`scripts/check-cluster-mixed` updates a cluster from the version released
last, a box at a time: what boxes say to each other has to be understood by
that version too.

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

- Each box has two keys of its own, Ed25519 and ML-DSA-87, made the first
  time it starts. They are the box's identity in a cluster. Its id is worked
  out from both, so it cannot be claimed by another box.
- Boxes talk over TLS 1.3, and each end proves that it has both keys. They
  are plain keys and not certificates: the member list says which keys belong
  to the cluster, nothing in them runs out, and a box whose clock is wrong
  can still join.
- **A box is never a person.** A box's keys let it ask another box
  for the things in section 6 and nothing else. It is never treated as an
  Owner session. The current version treats a member's certificate as a
  signed-in administrator; that is not carried (#391).

## 4. The member list

One record per box:

| Field | Meaning |
|---|---|
| id | the box's permanent id |
| name | the name its Owner gave it |
| authority | the fingerprints of the box's two keys |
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
- No box can say of itself that it joined again: only the member that let it
  in can. The other members hear of a removal before the removed box does.
  If that member stops before a third box has heard from anybody, the third
  refuses the one that came back until it has heard from a member that knows.
- A list holds 64 records, with those of removed boxes, and takes in no more.
  Nothing clears them yet.
- A box that finds itself marked removed becomes a cluster of one, keeps its
  own data, and tells its Owner.
- A box that stops answering stays in the list, shown as not answering, until
  it returns or an Owner removes it. Nothing expires by itself.

## 5. Joining and leaving

Four ways in. In none of them does a password cross between boxes (#359).

1. **Installed by a member** (#431). The Owner opens "add a machine" on a
   member; the member installs the blank machine and hands it a membership
   made for it during the install. The new box arrives joined.
2. **A new box that nobody has claimed** (#359). It appears by itself on the
   page of every member, and an Owner accepts all that wait with one click.
   The page and the new box's own screen show the same six digits. Comparing
   them is optional, and the page says what is risked without it: somebody on
   the network could pass another machine off as the new box.
3. **A box already in use** (not built). It shows a short code, which an
   Owner types on a member. Until this is built such a box is not offered.
4. **By a pass** (#746). An Owner of the box that starts machines with no
   disk makes a pass there: for so many machines, for so many hours. A
   machine with no disk that starts from that box while the pass holds
   joins with no yes for that machine. It is not a member as the others
   are: see "A machine that only works" below.

The six digits come from the connection, both boxes' keys and a number from
each box. The accepting box promises its number before it sees the other, so
a machine between the two has one chance in a million of the same digits on
both, each time it tries. So each box begins at most 32 times in the ten
minutes that digits last, and four times with one address. Somebody with one
address has a few chances in 100,000; somebody with dozens of addresses on
the network, about one in a thousand. They can also use the tries up, and so
keep a new box from being accepted while they stay. The click goes to exactly the keys the digits were shown for, and the
new box takes a membership only from a box it worked out digits with.

A box that nobody has claimed joins whichever cluster accepts it first, as its
setup page is open to whoever opens it first. Nothing is on it yet. An Owner
whose new box does not appear, or shows another cluster, starts it again from
its stick.

A box that joined has no accounts. It shows which cluster it is in, and
nobody can claim it: whoever could would be an Owner of a member. The one
way to put accounts on it from its own page is to restore a box onto it,
which takes a backup on a drive plugged into the machine and that backup's
recovery code.

**A machine that only works** (#746). Nobody chose a machine that came in
by a pass, so it is trusted with nothing. Its record says when the pass
ends, and until then:

- it is given work: the other boxes ask it, as they ask each other;
- it is given no account, no key an Owner typed in for every box, and not
  the authority for `pipeos.local`, and it never answers to that name;
- what it says of the member list is not taken in, on any box, and of the
  questions in section 6 it may ask three: `here`, `updating`, `leaving`;
- it gets no role, and "Make a team" and "Update every box" leave it out;
- at the pass's end it says that it leaves, and switches off. Its record
  ends then whatever is heard of it.

The pass is a word that the box hands out with the start, in the menu the
machine fetches before it has the system. So **whatever machine starts from
that box while the pass holds has the pass**, as it has the system image.
What bounds a pass is its number of machines, its time, and that such a
machine only works. The machine does not send the word back: it shows a
digest of it with the connection, which nobody between the two can use on
another connection, and `pipeosd` on the box that made the pass counts the
machine in or refuses it. An Owner ends a pass at any moment; the machines
it let in stay until its time. Without a pass nothing changes: six digits,
an Owner's yes, and a member like the others.

**Replacing a box that died** (#433). The replacement is a new box: it is
accepted as any other (2 above), with keys of its own. The Cluster page then
offers "Restore a box onto it", which leads to the replacement's own page.
There the drive with the dead box's backups and its recovery code bring back
its people, jobs, files and keys for jobs. Its keys for speaking to the
others are in the backup, to say which box it was, and are never restored.
Nor are the accounts that had been copied to the dead box: they may have been
changed or taken away since. Each box that made some is asked for them as
they are now, and counts the replacement as having them from then on, so that
a later change or removal there reaches it. A box hands them over only while
it does not hear the dead one. One that is switched off cannot, nor can one
that has only just lost it, and after the dead box was removed nobody has
them to hand over. The page names who is then not brought back, and an Owner
copies them again afterwards. If the box would have no Owner that way, the
Owners in the backup stay, with the passwords it has, and the page says that
before and after. A member is believed when it
says that it takes a box's place, so one that somebody got hold of could be
handed the accounts, with their passwords as kept, of a box that is down.
Before anything is changed the page says when the backup was made and what
is lost, with when the other boxes last heard the dead one, and says so if
it still answers. The dead box is then removed from the list, and the
replacement takes its name and role. Schedules begin again from that moment.
A dead box that is switched on after all hears that it was removed, and its
first page says so.

Leaving: an Owner removes a box from any member. The others stop accepting
its keys at once, and it goes back to being by itself when it next hears them. Accounts and secrets that were copied to it from
other boxes are listed for the Owner, since a box that has been taken away
still holds them (#430; section 8).

## 6. What one box may ask another

This is every question there is (`Ask` in `crates/pipeos/src/boxes/talk.rs`;
`scripts/check-cluster` holds the two against each other). A box is never
taken for an Owner: whatever is not here is refused. A box with an Owner
opens no link to one that never was a member, and tells one that was taken
out only that it was. The last three are for a box that waits.

| Question | What it gets or does |
|---|---|
| `here` | that box's member list, version, last health verdict and whether it has the name |
| `authority` | the authority for `pipeos.local`, which every member holds |
| `work` | names and times of its jobs, what waits for review, its notices |
| `work-for` | the same, as much as the named person's role there lets them see |
| `files-for` | names and sizes of its files, if the named person's role there opens them |
| `owners` | who its Owners are, by name and the box each account was made on |
| `last-heard` | when that box last heard the named one |
| `in-place-of` | the accounts it copied to a box it no longer hears, for the one that takes its place |
| `count` | a piece of numbers sieved for primes |
| `take-account` | an account an Owner copies there |
| `drop-account` | the same account taken away again |
| `given` | names of the accounts and keys it gave a box that was taken out |
| `take-key` | a key an Owner typed in for every box, or its being forgotten |
| `update` | the newest version that box's own list offers, installed there |
| `updating` | whether it is updating, and its last health verdict, asked before a box updates itself |
| `back-plan` | the version it would go back to, and which parts of what it saved would be lost |
| `back` | it goes back to that version, as its own button does; refused if that is not the one |
| `power` | it shuts down, restarts, or restarts into its firmware's settings, as its own button does; one that cannot says why |
| `leaving` | it is told that the asking box is about to restart (section 7) |
| `compare`, `reveal` | the six digits; only a box that waits answers |
| `join` | the membership, for a box that waits, from one it worked out digits with |
| `join-to-work` | the member list and no more, for a machine that waits and showed a pass, from the box whose pass it is |

What is read, and only this:

- its health verdict, version and whether an update is under way;
- the version it would go back to and the names of what would be lost, for
  the page that asks an Owner whether every box goes back (#432);
- for the cluster page (#429): its jobs and next runs, what is waiting for
  review, its notices;
- for the Files page (#429, #220): the names and sizes of its files, never
  their contents;
- who its Owners are, to say who may be told of its jobs while it is down;
- what it gave a box that was taken out, to list it for the Owner: names of
  accounts and of keys, never a password or a key (#428);
- the member list, and when a named box of it was last heard;
- to sieve a piece of numbers for primes (#549): the one thing a box does
  for another. It is built in, has a largest size, runs without root after
  everything else on the box, and one at a time. What comes back is how
  many primes the piece has, its first and last, and its largest gaps, and
  the box that asked holds that against the piece before it uses it.

The names are all that crosses: of a job its name and next run, of a result
that waits its job and when it ran, of a notice one sentence without the
reason, and of a file its name and size. When a box was last heard is kept
by `pipeosd`, so that it can still be said after a restart. So are the jobs
it last said it has, and who its Owners were: each box that is up is asked
for both once a minute, and while it is down the cluster page lists the jobs
for somebody who was an Owner there, with when they were said (#433).

What a person sees of this is limited by that person's role on the box the
data came from (#429). The box that asks says for whom: the person's name,
and the id of the box their account was made on, which a copied account has
in common on every box (section 8). The box that is asked looks for that
account among its own and answers with what its role there lets them see:
notices to anyone, what waits for review to a Reviewer or an Owner, jobs to
an Owner, and file names to a Reviewer or an Owner, as its own pages do.
Somebody with no account there is told only that, and the box is shown as
present, with no contents. Two accounts that were made apart with one name
are two people.

**The box that asks is believed about who is signed in on it.** It proves
which member it is, and nothing about the person: no password and no session
crosses. So a member that somebody got hold of could name any person, and
read what the most trusted of them may see: names, sizes and times, never
contents, and it could change nothing. That is what a member could read
before, and it is why a box that was lost or taken is removed (section 5).

The cluster page shows this for every box. The Files page on the box that
holds `pipeos.local` also lists the other boxes' files, by box, each with a
link to the box that has it. Doing anything on another box (approving a
result, running a job, changing a setting, opening a file) happens on that
box's own dashboard, signed in there.

A box on the version before this one does not know `work-for`, `files-for`
or `owners`: it is shown as present, with no contents, and its jobs are not
listed while it is down. It asks `work` as it did, which names nobody, and is
answered in full; its own pages limit that by the person's role on it.

The exceptions, each started by an Owner and recorded on both boxes: copying
an account (#430), sharing a secret, keeping a backup on another box (#433),
and the member list itself.

And one more, since 2026-12-23: an Owner updates every box from one box's
Updates page (#376). The box that is asked installs the newest version its
own version list offers, checked against the release keys as when its own
button is pressed; the box that asks names no version and sends no file. One
box at a time, the asking box last, and it stops at the first box that is not
back on the new version and healthy, so a version that is not good reaches one
box. A box on a version from before this one does not know the question and
is updated by itself. One that is switched off when its turn comes is left
out.

**An Owner goes back on every box** (#432) from one box's Updates page. Before
they confirm, the box asks each other one which version it would go back to and
what would be lost there (`back-plan`), and the page says it for each. A box
that cannot go back is named and left as it is, as is one that does not answer
or runs a version from before these two questions. Then, one box at a time and
the asking box last, each is told to go back to the version that was read for
it (`back`), by the same checks as its own button, and it stops at the first
box that is not back on that version and healthy. One that is switched off when
its turn comes is left out. Going back loses what was saved in a newer format
since the update, so a member somebody got hold of could do that to the others:
only to the version each box itself ran before.

**A box waits for the others before it updates** (#432), when one box is
updated as when all are. Just before it would fetch, it asks each box that
answers whether it is updating and whether it is healthy. While one is
updating or is not healthy it does not begin: its page says which box it
waits for, asks again every few seconds, and goes on by itself. An Owner can
press "Update this box anyway", or call it off. When the update was asked for
by another box it does not wait, and that box is told why. A box that is
switched off is not waited for. One that said it was restarting for another
version is, for at most 15 minutes. A box on a version from before this one
is judged by its last health verdict. `pipeos upgrade`, typed on the box,
does not wait.

**Who may knock** (#359). What a box that is not a member can reach is
limited. "Stranger" is here an address no member was last heard from, or on a
link, keys that are not a member's. A box that has just started knows no
member's address until it first hears it.

| Way in | At once | Size | How long | A minute from one address |
|---|---|---|---|---|
| Boxes, TCP 7473 | 6 from one address, 20 from strangers, 32 in all | 128 KiB a line, 4 questions a link, from a stranger | 8 s | 30 links from a stranger |
| Boxes, UDP 7473 | one at a time; 64 boxes remembered, and members | 64 bytes | remembered 10 s | 120 from a stranger |
| Names, UDP 5353 | one at a time | 9000 bytes | nothing is kept | 300 questions about its names |
| Pages, TCP 80 and 443 | 24 from one address, 128 in all | 16 KiB of headers, 64 KiB of body without signing in | 20 s to ask, 20 s to take the answer | 1800 connections, 600 requests, 10 passwords |
| ssh, TCP 22, when on | 16 from one address; 4 logging in from one, 60 in all | as sshd has it | 30 s to log in | 120 connections |
| The runner's app, TCP 8080 | 32 from one address | the app's own | the app's own | 600 connections |

The last two are held by the firewall and `sshd_config`.

## 7. The name `pipeos.local` (#428)

- One member answers the name. Each box also answers its own name always.
- The holder is decided by join order among the boxes that are up. **The
  holder keeps the name until it goes down**; a box earlier in the order that
  comes back waits its turn.
- The holder says so to the other members every few
  seconds over the same link. When a member has not heard from the
  holder for a set time, the earliest box in the join order that is up takes
  the name and announces it on the network.
- **Before a planned restart the holder hands the name on** (#432): an
  update, going back, a backup brought back, or a restart typed on the box.
  Each stops the services first, and the dashboard, told to stop, lets the
  name go and tells the other members (`leaving`). The next in the order
  takes it at once. This adds at most 3 seconds to a restart. A member on a
  version from before this one does not know the message, and takes the name
  after the silence, as above. Power that goes says nothing.
- If the network splits, each half ends up with a holder. Nothing is shared
  beyond the member list, so both halves keep working; when the network
  heals, the later holder gives the name up.
- A box that has not joined never answers `pipeos.local` while a cluster on
  the same network does.
- **The target is under one minute** from the holder going down to the name
  answering again from another box. How long a laptop keeps the old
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
- **How a device comes to trust it**: the page `/trust`, open to anyone and
  linked from the sign-in and setup pages, gives the authority of the name
  the browser opened as a file, with the steps for that kind of device. The
  authority signs for its one name alone and is sent to every browser
  anyway, so the file gives nothing away. The first visit of a device still
  warns: only an outside authority could end that.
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

Built so far: the cluster's authority, handed over at join and replaced at a
removal. It is kept in `pipeosd`'s saved state until there is a vault (#439).
An Owner copies an account to the boxes they tick on the Users page, or to
every other box with one press, and takes the copies away from all of them
with another. What crosses is the password as a box keeps it, over the link
between members, and a box takes one only from a member. A copy is changed on
the box it was made on and copied again; an account that was made on a box is
never changed by another box. A box that had nobody on it has people from
then on, and no recovery code until an Owner there makes one.

**Whoever is refused at sign-in**, in a cluster, is shown a link to sign in on
each other box that is up: "If you signed in here before, your account may be
on one of these boxes". It is the same for every name, so it says of none
whether there is an account, here or elsewhere. A box does not say which box
a person was on.

**What a removed box was given.** Each box writes down, by the box they went
to, the names of the accounts it copied and of the keys it handed over, and
of the keys a member sent it, which are on that member. When an Owner takes a
box out, the page that follows asks every other member for its names and
lists them all, with what to do about them. It is read again from the first
page until an Owner there says it is done. It is kept and shown on the box
the removal was pressed on. A box that does not answer is named, since what
it gave may be missing. A key handed over before this was written down is
missing too, and so is a copy that no box knew of any more by then.

Not built: copying again by itself after a password changes.

A copy is changed and taken away only by the box that made it. Another
member can add an account beside it, and no more: or a box that somebody
got hold of could make itself the Owner that stays when it is removed.

When a box is removed, the others forget the accounts that were copied from
it, and it forgets those that were copied to it. An Owner stays where there
would be none otherwise, as that box's own: a box with jobs and files on it
is never open to whoever comes first. Such a box is in use, so it joins
again by the short code (section 5), which is not built. A box that was
lost or stolen does not hear that it was removed, which is why a password
that was on it is changed.

For the moment of a copy the dashboard holds the password as it is kept.
That is the one time it does (`docs/core.md` section 8).

## 9. Versions and updates (#432)

- Boxes one version apart work together fully. The member list and the
  questions in section 6 carry a format number so that a box can tell.
- A cluster updates one box at a time, each only when the others are up and
  healthy. No box directs the order; each checks the member list before it
  goes, as in the current version.
- The verdict that keeps or rejects an update on a box is that box's own.
- "Update every box" stops at the first box that does not come back on the
  new version and healthy, one that went back by itself included, and says
  which box and why it stopped.

## 10. Size

Designed and tested for up to four boxes on one network, as the
current version is, and shown as a list. More may work and is not promised.

## 11. From the current version

| | |
|---|---|
| Carried (as behaviour; the code is rewritten in Rust, `docs/core.md` section 8) | No head box; one cluster per box; nothing copied by itself; services and files per box; a box's own certificate authority as its identity; mutual TLS between members; discovery on the local network; one update at a time. |
| Changed | One box answers `pipeos.local`, where every box did. A box's keys are not an administrator. The member list has an order and keeps removals. Joining uses a code, not a password. Clustering is in the core, not something added. |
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
   under one minute, to be measured with a real laptop (#159).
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

## 14. Decided (2026-12-17)

1. **One click** accepts every new box that waits, and comparing the six
   digits is optional (section 5). This replaces the typed code for new
   boxes; a box already in use still needs one.
2. **Keys, not certificates, between boxes** (section 3). This replaces
   "two certificates per box" in section 13.

## 15. Measuring a cluster (#549)

One sum says how well a cluster shares out plain computing, and it is the
same sum each time, so that two clusters can be held beside each other. It
says nothing about the network between the boxes or about their storage:
those get measurements of their own.

- **The work.** Find the record gaps between the primes below a hundred
  billion: each gap that is larger than every gap before it. The count of
  primes comes with it.
- **Twice.** First the box it was started on does it alone, then every box
  that is up does it together. The second time over the first is how many
  times faster the cluster is than one box.
- **In pieces.** The numbers are cut into 250 pieces, and a box takes the
  next when it has finished one. From a piece come its count, its first and
  last prime, and its largest gaps. A box that is lost loses its piece to
  another.
- **Joined by one box.** Which gaps are records of the whole is known only
  with the pieces in order, and a gap can lie across two pieces. The box it
  was started on does that. It is the part no other box can help with, and
  its time is given.
- **Checked.** The count and every record gap are held against the
  published ones (OEIS A006880, A002386, A005250). A result that is not
  right says so; it is never only a time.
- **After everything else.** It runs with the lowest priority, so a box
  with other work is slower at it, and the result says when the box it was
  started on had other work.

`pipeos measure` prints the result as one line, and the Cluster page shows
the same line. "A short try" and `pipeos measure short` do a tenth of the
numbers, to see that it works; their times are not for comparing.

The line names the version of the work. It is 0 until the limit is settled
on the boxes pipeOS is shipped on, so that one box takes about a minute;
results of version 0 are not compared. A change to the limit, the pieces or
the method is a new version.

## 16. A team: the boxes' roles (#578)

A cluster becomes a team when each of four boxes has a role: one hands out
the work (coordinator), one writes it (builder), one tests it (tester), one
runs it (runner). What a role does is still to come; this is who has which.

- **Where it is kept.** A role is part of a box's record in the member list
  (section 4), with a count of how often it was set. Of two copies the one
  set last wins, as with a name, so every box comes to the same answer and
  nothing new is sent between boxes.
- **One press.** "Make this cluster a team" on the Cluster page gives the
  first four boxes, in the order they joined, the four roles. A cluster of
  three is a team too: its third box has the tester's work and the runner's
  as one role (tester-and-runner), and when a fourth has joined the same
  press gives the four roles. A cluster of fewer than three is refused.
  Every box of a team of three must know that role, which boxes before
  `2026.12.3` do not.
- **By hand.** An Owner gives any box any role, or none. A role is one
  box's: the box that had it has none after.
- **Where it is seen.** On the Cluster page of every box, before how the
  box is, and under the box's own name on each of its pages.
- **Any member may set it**, as any member may rename or remove a box: the
  boxes of a cluster trust each other (section 3).
- A list written before there were roles is read, and has none.
- **A key, typed once.** On the Secrets page of a box in a cluster, a key
  an Owner types in goes to every other box that answers, unless the Owner
  unticks "On every box of the cluster". It is the exception of section 6,
  "sharing a secret": sent at the moment it is typed, over the link the
  boxes prove themselves on, and written to the log of both boxes. No box
  can ask another for a key, and the dashboard cannot read one back.
  Forgetting a key forgets it on every box that answers. A box that did
  not answer is named on the page, and the key is typed in again when it
  is back.

- **What a role is on its box: a job.** A box that has a role has a job
  named `team`, which pipeOS writes and the box keeps running
  (`crates/pipeosd/src/team.rs`, `roles/`). It is a job like any other: its
  own user, the keys the role needs if the box holds them, and no site
  until an Owner said yes to it. A role tries the sites it needs before
  anything else, so the box's first page asks about all of them at once:
  pipe's for every role, Anthropic's for all but the runner, and GitHub's
  for all but the coordinator. They are then on "What leaves this box". A
  change made to its script is put back,
  and it is removed when the role is taken away. A box that has its own
  job of that name keeps it, and says so in its log.
- **The board.** The team talks on the board of the group its pipe key
  belongs to. A piece of work is a thread: its subject ends in a mark,
  `[REQUEST N/OF]`, its first line names the repository, and each box says
  in a reply what it did. The lines under the first say what else was
  asked: `branch: NAME`, and `merges: a person`. Nothing else is shared between the boxes for
  this, so a person reads the whole of it on pipe's site.
- **Asking.** On the coordinator's first page an Owner types what the team
  should build, and the repository at GitHub. Two more things can be
  said, and are for a repository with rules of its own, as pipeOS's is: a
  branch to work on that is not the repository's main one, and a plain
  yes or no, "A person merges" (#389). The coordinator has the
  assistant split it into at most five pieces, each a pull request, and
  posts them. An answer of the assistant's that cannot be read as pieces
  makes one piece of the whole.
- **Building.** The pieces of one request are written in order, each once
  the one before is in: the next may need it. A request waits for no
  other: while a piece is tested, read or merged, the builder writes the
  first open piece of the next request. A piece that was sent back comes
  before a new one. It fetches the
  repository, has the assistant write the piece on a branch `piece-N`,
  commits and sends it, opens a pull request, and replies `offered` with
  its address. Where the request named a branch, the piece starts from
  that branch and is offered against it; a branch GitHub does not have is
  `could-not`, with that reason. Where the repository has a `CLAUDE.md`,
  the assistant is told to read it and keep to it, and is not told how an
  office's small program is run; the tester's assistant is pointed to it
  the same way, for how the tests are run. The assistant runs there with no questions asked of anyone
  (`bypassPermissions`): what holds it is that it is a job, with its own
  user and the sites an Owner allowed. It has the keys the job was handed,
  as "What leaves this box" says.
- **Testing.** The tester takes a piece that is `offered`, has the
  assistant try it and end on `PASS` or `FAIL:` and a reason. What passes
  is merged at GitHub, and the reply is `merged`. What fails is
  `sent-back` with the reason, and the builder writes it again with that
  in front of it. After three times, or when there is no verdict, or
  GitHub will not merge, the reply is `could-not`, and the piece waits for
  a person. A person who replies `sent-back` and a reason sets it going
  again: the team goes by the first word of the last such reply, whoever
  wrote it. A person who replies `dropped` ends a piece for every role, as
  `merged` does, and the runner puts nothing out for it. The tester looks
  at every request's first open piece on each round, so one that waits for
  a person holds up no other request.
- **What the tester leaves alone.** A piece with the line `tester: NAME`
  is tried by that box, and by no other. Where a person merges, a piece that
  is in the branch already, with all that the builder sent, is `merged` and
  not tried. A thread of the group's owner that begins with `repository:`
  and has no mark is taken up by nobody, and the builder replies so.
- **How long a run is.** A role's job ends by itself within the hour and is
  started again at once, and begins no piece later than a quarter of an hour
  into it. A piece it is on may take it to two hours; then the box stops it, and
  what it did on that piece is lost.
- **A key that changes.** A role's job takes its keys when it starts, and
  runs for most of an hour. When a key is typed in again, or forgotten,
  the box ends every kept job that is handed that key, and starts it again
  as it does any kept job that ended, so the new key is in use within a
  minute (`jobs::stop_kept_handed`; `scripts/check-jobs`, "a key that is
  typed in again reaches a job that is kept running and has it, within a
  minute"). What a builder was writing at that moment is written again.
- **A person merges.** Where the request said so, the tester merges
  nothing: what passes is `passed`, with the pull request's address. The
  builder waits on that as it waits on `offered`, with the pieces of that
  request alone. On each round the tester
  asks GitHub how the pull request is: once somebody merged it the reply
  is `merged` and the team goes on, and one closed without a merge is
  `could-not`. A person who finds it wanting replies `sent-back` and the
  reason, as the tester would.
- **Running.** The runner takes a piece that is `merged`, lays out the
  repository's files as they are now, without their history, and starts
  them in place of what ran before: the executable file `run` at the top
  if there is one, which serves on the port in `PORT`, and otherwise the
  files as a plain website, of the branch the request named if it named
  one. A repository with no `run` and no `index.html` is nothing an
  office opens: the runner leaves it alone, says so in what its job
  prints, and writes no reply, so the piece stays `merged`. Otherwise it
  replies `running` with the address,
  `http://NAME.local:8080`. What stops by itself is started again. The
  builder is told of this, and that the box has Python 3, sqlite and the
  shell's tools and nothing else. What the program wrote beside its files
  is gone at the next piece.
- **The one port.** Port 8080 is open to the office's network while the
  box is the runner, and closed when it is not (`team.rs`). A job may
  answer there a connection that somebody else began; it cannot begin one
  from that port, so this is no way out for a job (`firewall.nft`, `chain
  output`; tried by hand in network namespaces on 2026-12-21, not in a
  check). It is plain HTTP: the box's certificate is the dashboard's.

Tested in `scripts/check-team`, "what a person asks for on the coordinator's
first page is on the board as pieces of work, each naming the repository",
"the builder writes the first piece and offers it as a pull request, and
leaves the next until that one is in" and "the tester tries what was
offered: it sends it back with the reason, and merges what the builder then
offers" and "what was merged is running on the runner's box within a minute,
where the office can open it" and "a request that names a branch and says
a person merges: the builder offers against that branch, the tester passes
it and merges nothing, and the team goes on once a person merged; while it
waits the builder writes another request's piece, and none that a person
dropped; what is no website the runner leaves alone", against stand-ins for pipe, Claude
Code and GitHub; and in
`scripts/check-cluster`, "one press makes the four boxes a team,
an Owner gives a box another role, and every box's page says which box has
which" and "an Owner types a key in once and every box holds it, unreadable
on the way; forgotten on one, it is gone from all", and in
`crates/cluster/src/members.rs`.

## 17. The resident: each box's own assistant (#440)

A box whose Owner turned the assistant and the board on has a resident: a
job named `resident` that pipeOS writes and the box keeps running
(`crates/pipeosd/src/resident.rs`, `roles/resident.sh`). It is what the
old version's boxes had and this one first left out: an assistant that
stays on the box, is written to in plain words, and does the work there.

- **Writing to a box.** On the board of the group the pipe key belongs
  to, a thread whose subject begins with the box's name and a colon is
  for that box, and one that begins `everyone:` is for every box. Each
  reply a person adds to the thread is read too.
- **One conversation for each thread.** The resident hands what was
  written to Claude Code and keeps that conversation in its own files, so
  the next message in the thread is answered by an assistant that knows
  the ones before it, also after a restart.
- **Its answers** are replies in the thread that begin with the box's
  name in brackets. No box answers a box: only what a person wrote is
  work, so two boxes cannot keep each other busy.
- **It works for one person.** pipe says who wrote each post. Only what
  the owner of the group wrote is handed to the assistant; anyone else who
  may write there is told so in a fixed sentence, and nothing is done.
  (By the board's word for who wrote it. Checking the owner's own key
  comes with private messages.)
- **Its walls are a job's.** Its own user, the three keys an Owner kept
  on the box, and no site until an Owner said yes to it. It is not root
  and changes nothing of the system.

- **Its own name at pipe.** An Owner makes one cluster key at pipe.online
  and types it in once, on the Secrets page (`/secrets/pipe`). Each box of
  the cluster shows it to pipe with the box's name and is given a name of
  its own there, the Owner's with the box's after it (`sam-desk`), and a
  key that signs in as that name alone. That is the box's pipe key. The
  cluster key is handed on from box to box and kept by none
  (`crates/pipeos/src/pipe_key.rs`). Revoked at pipe, it signs every box
  out. Before this the boxes shared one pipe key and were one name on the
  board. A box that joins the cluster later needs the cluster key typed
  again.

Not yet: private messages to a box, and build tools.

## 18. Boxes with no disk (#715)

Built. A member may start machines that have no disk, over the network;
one member at a time, the one whose switch was set last.
Such a box is blank and a new box at every start, is in the cluster only
after an Owner's yes for it, and is served only while an Owner has that
switched on (Sam, 2026-12-31). The design is `docs/boot-and-update.md`
section 15. What it changes here:

- Section 5: a machine started by a member comes in by the second way, as a
  new box that nobody has claimed, with two differences: it never offers a
  setup page, and one click accepts one machine.
- Section 4: the record of a blank box carries a time at which it ends, and
  is dropped by every member once that is past. These are the first records
  that go by themselves. Built (`Members::add_until`, `renew`, `drop_ended`
  and `merge_at` in `crates/cluster`; `pipeosd` renews and drops each time
  it is told who was heard).
- Section 9: a blank box runs the version of the box that started it, and
  changes version by being started, and accepted, again.
- Section 2: nothing is kept on a blank box. What it is given as a member
  it holds in memory, and what must last is kept on a box with a disk.
- Section 1: the boxes are no longer all alike. One with a disk carries the
  blank ones, which cannot start while it is off.
- The member with a disk need not be a box. A computer that runs the two
  programs of a release under its own system (`scripts/start-machines`) is
  a member as any other to the rest: it holds the list and the people,
  starts the machines and accepts them, and does no work. A cluster may
  then have no box with a disk at all.
