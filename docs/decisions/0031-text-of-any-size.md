# ADR-0031: A text file of any size opens, read a piece at a time

- Tanner: "I don't think there should be a limit to what we can open. Unless it's impossible."
  (2026-12-22). A `.csv`, `.txt`, `.json`, `.log`, `.md` or source file over 1 MB had shown as a
  file that holds no text. Any size of them opens now (`long::Long`); a file of up to 1 MB is read
  whole, coloured and typed in exactly as before.
- One thread reads the file once from its start and keeps where a row starts at every 64 KB; another
  reads the rows in view and up to 400 on each side, and holds only those. So the first rows show at
  once, the view scrolls as far as the count has come, any row is found by reading 64 KB, and memory
  does not grow with the file: a gigabyte's places come to 256 KB. To draw, the window reads none of
  the rows itself: it waits at most 4 ms for them, draws the ones it has and asks again on the next
  frame. Finding the row at a place in the file, as when the view changes its width, and finding
  what a delimited file is divided by as it opens do read on its thread, at most 64 KB and 1 MB, so
  a slow disk can hold it for that long. What is copied is read on another.
- What a row is belongs to the kind of file. A delimited file's is a record, by the rules a small
  one is read by (a quoted field may hold line breaks), and it shows as a table with its columns and
  rows as counted so far. A cell shows its first 400 characters and copies whole. Any other text's
  row is a line, or part of one broken where a small file's line is broken: writing (`.txt`,
  Markdown) at the view's width, code and logs at 1,000 columns. No row is longer than that, so one
  line of a gigabyte opens and scrolls as a file of short ones does.
- It is read, selected and copied, and not typed in. A change near the start of a file writes
  everything after it again, and what is taken back, merged and coloured is worked out from the
  whole text. Typing says "This file is too large to change here." where the person last pressed;
  nothing says so before. A Markdown file this large shows its text, not its blocks, and code this
  large is not coloured, since a line's colours depend on every line before it.
- A file that only grew, as a log does (the same file on the disk, with the same bytes at its start
  and where the count was), is counted on from there: the place in it and what is selected stay. Any
  other change is read again from the start. A change of the same length between those, saved
  together with more at the end, is not seen: the rows show as they are, but their numbers may be
  off until the file is opened again.
- A byte that is no UTF-8 shows as the letter Windows' Western code page gives it, and a NUL as the
  replacement mark. UTF-16 is not read as text, in a file of any size.
- Limits that stay: 1 MB of one record (a quote never closed makes a record of the rest of the
  file), whose cells from there on are not copied, which says so, 100,000 columns, and 64 MB copied
  at once, which says so.
- **Rejected:** mapping the file into memory (a file cut short while it is open would end the app);
  an index kept beside the file or in the app's data (ADR-0007); an editor over pieces of the file
  (a piece table): it types at once, but saving still writes the file again, and a file of this size
  is made by a program, which writes it again itself.
