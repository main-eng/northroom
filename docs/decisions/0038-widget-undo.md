# ADR-0038: A widget goes back to how it was

- An agent changes a widget by writing its file again, and the one before is gone. Asked in a new
  conversation to put back what another had redesigned, Claude Code did it for 4 of 5 pages, to the
  letter, by reading the other conversation's own records; for the fifth it found nothing and said
  so (2026-12-31). Those records are one maker's, on one computer, for as long as it keeps them. So
  Northroom keeps how each widget was (`page::versions`).
- **A page is kept as it loads on Home**, whoever changed it, in the app's own folder. Watching what
  is shown catches every writer, which no agent's record does, and what nobody saw is no version to
  go back to. Only a pinned page is kept, and only its HTML file: a page in a tab may be anything,
  and a widget's data is the person's and goes on from where it is.
- **Twenty versions of each at the most**, thinned by time so that the last hours have many and last
  month still has one; none of a page longer than 1 MB. Changes less than a minute apart are one,
  since an agent writes, looks and writes again. A version is as old as its file says, unless the
  file came later than that: one put in the page's place keeps a time of its own, so it is as old as
  when it was seen (2027-01-01). They go 30 days after the page does, counted from when it was first
  missed.
- **Two ways back.** **Go Back** in the notice on a widget that broke (ADR-0033), and
  `put_widget_back` for an agent that is asked (ADR-0030), one change back or to how it was at a
  time. What is in place is kept first, so going back can itself be taken back, and a version the
  person went back from is passed over by the next one.
- **Left out:** Undo on Home. A widget that a job writes every hour would put its figures on top of
  what the person moved, and ⌘Z would bring back old ones. A list of versions to look through
  (ADR-0002). One before the app that keeps them was installed, and the changes made while Home was
  not in sight, of which the last counts.
- **Rejected:** leaving it to the agents (above). Git in the person's folder: it is theirs, and most
  have none. The system's own versions: Windows and Linux keep none unless the person set it up.
