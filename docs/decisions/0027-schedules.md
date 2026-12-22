# 0027 Schedules: a time and a prompt
**Decision** (D-9). A person can have the same thing said to a new agent at a time: once, on days of the week, or every so many minutes. A schedule is a name, a folder, what runs there with what access, the words, and when. Nothing else starts one: no webhook, no event, no address that listens (SI-20). It is kept in a file of the host's, as folders are (`schedules.json`, 0600), not in the journal, whose tables stay as they are.

**What a start is.** A session of its own with one agent, as if its person had begun it that moment: the same check of the folder and of what the program may do with it (SI-5), the same question before the program starts, the same questions while it works. Nothing is allowed ahead. A schedule can therefore end up waiting for its person, and that is right: what it asks stands under "Needs you" with everything else that waits. That a schedule began it is on the record (SI-23), and before it begins the slot it is for is on the drive, so that a crash never starts one twice.

**Who makes one.** A client with the token: a person in the window or in a terminal. An agent has no tool for it, its key opens nothing of it, and the file is in the folder agents never see (SI-2).

**The clock.** A time of day is that of the computer, wherever it is then: the zone is looked up each time and not kept. Each day has a schedule's time once. In the hour that does not exist in spring it starts at the first minute that does; in the hour that comes twice, the first time. "Every" counts real minutes from when it was set or turned on, 15 at least. What comes next is counted from the last slot that was dealt with, never from now: a clock that is put back repeats nothing. One that is put back by more than a day was wrong before, and what comes next is counted from the time it has now.

**What was missed.** The host starts nothing while the computer sleeps or it does not run itself. When it is back, the last slot is started if it is less than six hours past, and is otherwise said to be missed; those before it are counted and not made up for. So at most one start comes of any time away. While what a slot began is still at work, or waits, the next one is skipped, and that is said too.

**When it stops by itself.** After three starts in a row that failed, a person's no among them, or when another folder is at its path (T2): it is off, with why, until its person turns it on. One for a single time is off once that has come.

**The host stays.** While one is on, the host does not end for want of a window: it would miss it. After the computer starts, nothing runs until Axiom has been opened (W-59 would change that). The page says both.

**Numbers.** 32 schedules, the last 10 starts of each. One start of each at a time is all the bound there is beside those of the host: a second one that waited for places behind others that wait for a person would only be late.

**A dependency.** `jiff` (MIT or Unlicense), with its core: which offset holds where and when is a table of the world's laws, and std has none. It reads the system's own table on macOS and Linux and brings one for Windows, which has another kind. `chrono` needs two more crates for the same and does not say that an hour is missing; `libc`'s `mktime` is `unsafe` and decides silently.

**Alternatives.** A yes when the schedule is saved that covers its program's start later, bound to the exact command: work would begin with nobody there, which is what most people want of a schedule. It is not here because it is the first permission that outlives a session, and so a change of what a yes means (0008); it can be added without changing anything above. T3 Code's runs go on in one thread, start without a person, and may be made by agents. cron, launchd or the Task Scheduler: a second owner of what runs, outside the audit and the one spawn path (SI-7).

**Risk.** A person who is away finds a question and not an answer. Many who never look leave sessions that wait; one for each schedule at most. A host that stays for a schedule also outlives an update of the application, which nothing tells it of yet: until it is stopped, it is the old one that starts what comes. **Look again** when starting at login comes, and when it is known how often a start waited for nothing but its yes.
