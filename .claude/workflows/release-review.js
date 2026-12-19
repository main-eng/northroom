export const meta = {
  name: 'release-review',
  description: 'Review every commit since the last Northroom release with four Claude reviewers and Codex, keep only the findings shown to be real, and record the commit the release tag must be',
  whenToUse: 'Before a Northroom release, once the commits that will ship are in (the "Northroom X.Y.Z" bump too), and before scripts/review-record.sh tag X.Y.Z. After fixing what it found, run it again: it then reads only the new commits. It starts five reviewers, so run it only when asked. Optional args: {base: "vX.Y.Z"} to read from an older release tag, {repo: "<path>"} when the session is not in the repository.',
  phases: [
    { title: 'Scope', detail: 'the last release tag, the commit to review and what is still unread' },
    { title: 'Review', detail: 'logic, security, Windows and Linux, DECISIONS.md, and Codex' },
    { title: 'Reproduce', detail: 'a failing test or a concrete repro for each finding, one agent at a time' },
    { title: 'Record', detail: 'the reviewed commit, which scripts/review-record.sh tag requires' },
  ],
}

// The release review (ADR-0010). The reviews of 1.6.1, 1.8.0, 1.10.0 and 1.13.0 each found bugs
// that every gate had passed: a crash, a shell injection, ⌘⌫ trashing a file the person had not
// chosen, a stranger's skin hanging the app at every start. The release refuses a commit the
// review did not read: apps/native/scripts/review-record.sh.

let settings = args
if (typeof settings === 'string') { try { settings = JSON.parse(settings) } catch { settings = {} } }
settings = settings && typeof settings === 'object' ? settings : {}

const SEVERITIES = ['critical', 'high', 'medium', 'low']
const BATCH_SIZE = 6

const SCOPE = {
  type: 'object',
  required: ['repo', 'base', 'commit', 'from', 'covered', 'files', 'stat'],
  properties: {
    repo: { type: 'string', description: 'absolute path of the repository' },
    base: { type: 'string', description: 'the `base` line of review-record.sh status' },
    commit: { type: 'string', pattern: '^[0-9a-f]{40}$', description: 'the `commit` line' },
    from: { type: 'string', description: 'the `from` line' },
    covered: { type: 'boolean', description: 'true when the `covered` line is yes' },
    files: { type: 'integer', description: 'files changed in from..commit' },
    stat: { type: 'string', description: 'the last line of git diff --shortstat from..commit' },
  },
}

const FINDINGS = {
  type: 'object',
  required: ['findings'],
  properties: {
    ran: { type: 'boolean', description: 'Codex only: false when Codex could not run' },
    reason: { type: 'string', description: 'Codex only: why it could not run' },
    findings: {
      type: 'array',
      items: {
        type: 'object',
        required: ['title', 'file', 'line', 'severity', 'scenario', 'repro'],
        properties: {
          title: { type: 'string', description: 'what goes wrong, in one plain sentence' },
          file: { type: 'string', description: 'path from the repository root' },
          line: { type: 'integer', description: 'the line at the reviewed commit' },
          severity: { type: 'string', enum: SEVERITIES },
          scenario: { type: 'string', description: 'what a person or an input does, and what then goes wrong' },
          repro: { type: 'string', description: 'the test or the steps that would show it' },
        },
      },
    },
  },
}

const VERDICTS = {
  type: 'object',
  required: ['verdicts'],
  properties: {
    verdicts: {
      type: 'array',
      items: {
        type: 'object',
        required: ['number', 'verdict', 'evidence'],
        properties: {
          number: { type: 'integer', description: 'the finding\'s number in the list you were given' },
          verdict: {
            type: 'string',
            enum: ['reproduced', 'refuted', 'duplicate', 'cannot-run-here'],
            description: 'cannot-run-here: it needs a platform or hardware this computer lacks, and no test of its platform-free part could show it',
          },
          duplicate_of: { type: 'integer', description: 'with duplicate: the number of the finding it repeats' },
          severity: { type: 'string', enum: SEVERITIES, description: 'the severity the evidence supports' },
          evidence: { type: 'string', description: 'reproduced: the failing test\'s name and the lines of its failure, or the exact steps and the wrong output; refuted: what in the code prevents it, with file:line' },
          test: { type: 'string', description: 'reproduced by a test: its code, for the fix to keep' },
        },
      },
    },
  },
}

const RECORD = {
  type: 'object',
  required: ['exit_code', 'last_line'],
  properties: {
    exit_code: { type: 'integer' },
    last_line: { type: 'string' },
  },
}

const READ_ONLY = 'Read only: never edit, stage, commit, stash, check out, tag or push anything in the repository, ' +
  'and build nothing (another session may be building on this machine).'

const REVIEWERS = [
  {
    key: 'logic',
    label: 'Logic',
    brief: `Logic and correctness. Look for: a panic or crash (a string cut at a byte offset inside a
letter, an unwrap or index on input, arithmetic that overflows); state that is wrong after a sequence
of actions; races between threads or processes; a failure that loses what the person made or said;
an error path that skips cleanup; a request answered after its owner ended; and anything the app or
an agent does that moves the selection or focus, so that a later key acts on what the person did not
choose.`,
  },
  {
    key: 'security',
    label: 'Security',
    brief: `Security. Everything from outside the app is untrusted: files from strangers (skins, SVG,
fonts, pictures, documents, archives), what an agent writes or names, the phone link, the network
and update feeds. Look for: input read on the thread that draws (a pipe, /dev/zero, a link, a huge
file) that hangs the app; sizes taken from what a file says instead of what is read; compressed data
inflated without a limit; shell commands or terminal lines built from names or words; paths that
leave their folder; files for the person alone not written 0600; secrets in logs; a signature or
key check that can be skipped.`,
  },
  {
    key: 'platforms',
    label: 'Windows and Linux',
    brief: `Windows and Linux. The Mac this review runs on never runs this code. Look for: paths
compared or written as text with "/" where Windows writes "\\" and roots at "C:/"; a Windows path
written into Markdown, a URL or JSON, where "\\" before punctuation is an escape; file names Windows
cannot have (a quote, a colon, a trailing dot) made in code or tests; case-insensitive file systems;
CRLF; hidden-file rules; cfg(target_os) code the Mac never compiles (read it as a compiler would:
imports, types, unused items); shells other than sh; and tests that assume "/", a Unix clock or
permissions. A test that fails early on one platform hides its later asserts there.`,
  },
  {
    key: 'decisions',
    label: 'Against DECISIONS.md',
    brief: `The project's own rules: DECISIONS.md (every ADR and the Design rules), CONTEXT.md, and
.claude/skills/code-standards/SKILL.md. Look for: a replaced part not deleted in the same change; a
reader kept for an old format; a magic value; a boolean flag parameter; a catch-all arm on a domain
enum; module-level state; a clock that is not injected; an error swallowed; a dependency without its
reason; a function likely over cognitive complexity 10; an ADR, README or comment the change made
untrue; and drawing that breaks the Design rules. Name the rule broken with its ADR or section.`,
  },
]

function reviewPrompt(scope, reviewer) {
  return `You are one of five independent reviewers of a Northroom release. Review the commits
${scope.from}..${scope.commit} in the repository at ${scope.repo} (${scope.stat}).

Your lens: ${reviewer.brief}

Read the change with git (git -C ${scope.repo} diff ${scope.from}..${scope.commit}, a file at a time
when it is large) and read the code around each change at ${scope.commit} (git show
${scope.commit}:<path>), not the working tree, which other sessions are changing. Also check every
line of REVIEW.md's "Always check" list that touches your lens.

Report only bugs in what these commits added or changed, or that they newly reach: each with the
file and line at ${scope.commit}, what a person or an input does and what goes wrong, and the test or
steps that would show it. Leave out style, naming and taste. Report nothing you could not tie to a
line. Another agent will try to reproduce each finding, so a vague one costs it time and is dropped.

${READ_ONLY}`
}

function codexPrompt(scope) {
  return `Run Codex, OpenAI's coding agent, as the fifth reviewer: a reader from another company. Do
not review the code yourself; your job is to run Codex once and report what it found.

1. Write this prompt to a new temporary file (mktemp), word for word:
---
Review the commits ${scope.from}..${scope.commit} of this repository for bugs: crashes, wrong
behaviour, security holes (files from strangers, shell commands built from names, input read on the
UI thread), and code that breaks on Windows or Linux. Read the diff with git and the code at
${scope.commit}, not the working tree. Check REVIEW.md's "Always check" list. For each bug give the
file, the line at ${scope.commit}, what goes wrong, and how to show it. No style comments. Change no
file.
---
2. Run, from ${scope.repo}, with the Bash tool in the background (it can take 30 minutes; start it
once and wait for it to finish):
   codex exec --sandbox read-only --ephemeral --color never -C ${scope.repo} -o <a second temporary file> - < <the prompt file>
3. Read the second file: it is Codex's last message. Turn each bug it names into a finding, keeping
its words; check that each file and line exists at ${scope.commit} (git show), and drop one that
does not. Delete both temporary files.

If codex is not installed, is not signed in, is refused, or fails twice, return ran: false with the
reason and no findings. Otherwise return ran: true.

${READ_ONLY}`
}

function reproducePrompt(scope, batch) {
  const list = batch.map((f, i) => `${i + 1}. [${f.severity}] ${f.file}:${f.line} (from ${f.reviewer}): ${f.title}
   Scenario: ${f.scenario}
   How to show it: ${f.repro}`).join('\n')
  return `Reviewers of the Northroom commits ${scope.from}..${scope.commit} (repository: ${scope.repo})
reported the findings below. Find out which are real by showing them. A finding you can only argue
for is not reproduced.

${list}

For each one, in order:
- Show it with a test that fails at ${scope.commit} (the fix will keep the test), or with a concrete
  repro: the exact input or steps and the wrong output you saw.
- If two findings are the same bug, reproduce it once and mark the other duplicate.
- If the code prevents it, say refuted and name the file:line that prevents it.
- A Windows or Linux bug: show its platform-free part with a test where you can (a path written the
  way Windows writes it, say). Only when nothing on this computer can show it, cannot-run-here.

Work in a scratch copy of the reviewed commit, never in the repository, which other sessions share:
  scratch=$(mktemp -d) && git -C ${scope.repo} archive ${scope.commit} | tar -x -C "$scratch"
Run every cargo command from the scratch copy through ${scope.repo}/apps/native/scripts/with-build-lock.sh,
with CARGO_TARGET_DIR set to the repository's own target folder for that workspace (for example
${scope.repo}/apps/native/core/target), each under 15 minutes, and run only the tests you wrote, by
name. Delete the scratch copy when you are done. Never edit, stage, commit, stash or check out
anything in the repository itself.`
}

const order = s => SEVERITIES.indexOf(s)

// --- Scope ----------------------------------------------------------------------------------
phase('Scope')
const repoHint = settings.repo
  ? `The repository is ${settings.repo}.`
  : 'The repository is the git repository of the current directory if it has apps/native/scripts/review-record.sh; ' +
    'otherwise find that file below the current directory (find . -maxdepth 4 -path "*/apps/native/scripts/review-record.sh") and use its repository.'
const scope = await agent(`Find what the Northroom release review must read. ${repoHint}

Run exactly, from the repository root:
  apps/native/scripts/review-record.sh status${settings.base ? ' ' + settings.base : ''}
It prints base, commit, from and covered. Then run git diff --shortstat <from>..<commit> and count the
files it names. Report those values as they are; run nothing else. ${READ_ONLY}`,
  { label: 'scope', phase: 'Scope', schema: SCOPE, effort: 'low' })

if (!scope) return { reviewed: false, next: 'The scope agent did not finish, so nothing was reviewed. Run /release-review again.' }
if (scope.covered || scope.files === 0) {
  log(`${scope.base}..${scope.commit.slice(0, 10)} is already reviewed`)
  return {
    reviewed: true,
    base: scope.base,
    commit: scope.commit,
    findings: [],
    next: `Nothing new since the last review. The release tag can be made: apps/native/scripts/review-record.sh tag <version>.`,
  }
}
log(`Reviewing ${scope.from}..${scope.commit.slice(0, 10)} (${scope.stat}) since ${scope.base}`)

// --- Review ---------------------------------------------------------------------------------
phase('Review')
const reviews = await parallel([
  ...REVIEWERS.map(r => () => agent(reviewPrompt(scope, r), { label: r.label, phase: 'Review', schema: FINDINGS })
    .then(result => ({ reviewer: r.key, result }))),
  () => agent(codexPrompt(scope), { label: 'Codex', phase: 'Review', schema: FINDINGS, effort: 'low' })
    .then(result => ({ reviewer: 'codex', result })),
])

const claudeMissing = REVIEWERS.filter(r => !reviews.some(x => x && x.reviewer === r.key && x.result))
  .map(r => r.label)
const codex = reviews.find(x => x && x.reviewer === 'codex')?.result
const codexRan = Boolean(codex && codex.ran !== false)
if (claudeMissing.length) log(`Did not finish: ${claudeMissing.join(', ')}. The review is incomplete and will not be recorded.`)
if (!codexRan) log(`Codex did not review: ${codex?.reason || 'its agent did not finish'}. The four Claude reviews stand.`)

const found = reviews.filter(x => x && x.result).flatMap(x =>
  (x.result.findings || []).map(f => ({ ...f, reviewer: x.reviewer })))
log(`${found.length} finding(s) to reproduce`)

// --- Reproduce ------------------------------------------------------------------------------
// One agent at a time: each builds, and the machine runs one Rust build at a time. Findings in
// one file go to the same agent, so it can tell when two are the same bug.
phase('Reproduce')
const byFile = [...found].sort((a, b) => a.file.localeCompare(b.file) || a.line - b.line)
const batches = []
for (const f of byFile) {
  const last = batches[batches.length - 1]
  const sameFile = last && last[last.length - 1].file === f.file
  if (last && (last.length < BATCH_SIZE || sameFile)) last.push(f)
  else batches.push([f])
}

const reproduced = []
const cannotRunHere = []
let refuted = 0
let duplicates = 0
let unchecked = 0
for (let b = 0; b < batches.length; b++) {
  const batch = batches[b]
  const answer = await agent(reproducePrompt(scope, batch),
    { label: `reproduce ${b + 1}/${batches.length}`, phase: 'Reproduce', schema: VERDICTS })
  const verdicts = new Map((answer?.verdicts || []).map(v => [v.number, v]))
  batch.forEach((f, i) => {
    const v = verdicts.get(i + 1)
    if (!v) { unchecked++; return }
    const kept = { ...f, severity: v.severity || f.severity, evidence: v.evidence, ...(v.test ? { test: v.test } : {}) }
    if (v.verdict === 'reproduced') reproduced.push(kept)
    else if (v.verdict === 'cannot-run-here') cannotRunHere.push(kept)
    else if (v.verdict === 'duplicate') duplicates++
    else refuted++
  })
}
reproduced.sort((a, b) => order(a.severity) - order(b.severity))
cannotRunHere.sort((a, b) => order(a.severity) - order(b.severity))
log(`${reproduced.length} reproduced, ${cannotRunHere.length} need another platform, ${refuted} refuted, ${duplicates} duplicates` +
  (unchecked ? `, ${unchecked} not checked` : ''))

// --- Record ---------------------------------------------------------------------------------
phase('Record')
const complete = claudeMissing.length === 0 && unchecked === 0
let recorded = false
if (complete) {
  const wrote = await agent(`Run exactly this one command, and report its exit code and the last line it printed:
  ${scope.repo}/apps/native/scripts/review-record.sh write ${scope.base} ${scope.from} ${scope.commit}
Run nothing else.`, { label: 'record', phase: 'Record', schema: RECORD, effort: 'low' })
  recorded = wrote?.exit_code === 0 && String(wrote.last_line).startsWith('recorded:')
  if (!recorded) log(`The record was not written: ${wrote ? wrote.last_line : 'its agent did not finish'}`)
}

const next = !complete
  ? 'The review is incomplete (see the log), so nothing was recorded and the release tag cannot be made. Run /release-review again.'
  : reproduced.length || cannotRunHere.length
    ? 'Fix each reproduced finding with its test, failing first, and commit; then run /release-review again, which reads only the new commits. ' +
      'A finding that needs another platform waits for GPUI Shell on that platform. When nothing is left to fix: apps/native/scripts/review-record.sh tag <version>.'
    : 'Nothing was reproduced. The release tag can be made on this commit: apps/native/scripts/review-record.sh tag <version>.'

return {
  reviewed: complete,
  recorded,
  base: scope.base,
  range: `${scope.from}..${scope.commit}`,
  reviewers: {
    ...Object.fromEntries(REVIEWERS.map(r => [r.key, reviews.find(x => x && x.reviewer === r.key)?.result ? 'done' : 'did not finish'])),
    codex: codexRan ? 'done' : `did not run: ${codex?.reason || 'its agent did not finish'}`,
  },
  reproduced,
  cannot_run_here: cannotRunHere,
  refuted,
  duplicates,
  next,
}
