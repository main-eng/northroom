#!/bin/sh
# What the release review read, and the guard that a release is that commit (ADR-0010).
# `/release-review` (.claude/workflows/release-review.js) reads every commit since the last
# release tag and records the commit it read. A release tag is made here, only on that commit,
# and carries it; the release workflows refuse a tag that does not.
#
#   scripts/review-record.sh status [<base tag>]
#     Prints what the next review must read: `base` (the last release tag, or <base tag>),
#     `commit` (HEAD), `from` (where reading starts: base, or the commit the last review of the
#     same base ended at) and `covered` (yes when HEAD is already read).
#   scripts/review-record.sh write <base tag> <from> <commit>
#     Records that <base tag>..<commit> is read. <from> is where this review started: <base tag>,
#     or the commit the record already ends at.
#   scripts/review-record.sh tag <version>
#     Makes the annotated tag v<version> on HEAD when the record ends at HEAD, its base is the
#     last release tag or older, and core/Cargo.toml at HEAD is <version>. Pushes nothing.
#   scripts/review-record.sh tag-unreviewed <version>
#     Makes the tag on HEAD without a review, for a release the owner wants out quickly. The tag
#     says so. The version is still checked.
#   scripts/review-record.sh verify <tag> [<commit>]
#     Refuses unless <tag> is annotated and names the commit it points at (and <commit>, when
#     given) as reviewed, or as released without a review. The release workflows run this on the
#     tag they build.
#
# The record is `northroom-release-review` in the checkout's git folder: never committed, since
# a commit after the review is what the record guards against.
set -eu
cd "$(dirname "$0")"
refuse() { echo "review-record.sh: $1" >&2; exit 2; }

record=$(git rev-parse --path-format=absolute --git-common-dir)/northroom-release-review
release_tags='v[0-9]*'

commit_of() { git rev-parse --verify --quiet "$1^{commit}" || refuse "no commit named '$1'"; }
# The newest release tag in the history before <commit>, so a tagged commit's base is the release
# before it.
last_release_before() {
  git describe --tags --abbrev=0 --match "$release_tags" "$1^" 2>/dev/null \
    || refuse "no release tag before $1"
}
record_field() { [ -f "$record" ] && sed -n "s/^$1 //p" "$record" | head -1; }
is_ancestor() { git merge-base --is-ancestor "$1" "$2"; }
short() { git rev-parse --short=10 "$1"; }

show_status() {
  head=$(commit_of HEAD)
  base=${1:-$(last_release_before "$head")}
  is_ancestor "$base" "$head" || refuse "$base is not in the history of HEAD"
  from=$base
  recorded_base=$(record_field base || true)
  recorded=$(record_field commit || true)
  if [ "$recorded_base" = "$base" ] && [ -n "$recorded" ] && is_ancestor "$recorded" "$head"; then
    from=$recorded
  fi
  covered=no
  [ "$(commit_of "$from")" = "$head" ] && covered=yes
  printf 'base %s\ncommit %s\nfrom %s\ncovered %s\n' "$base" "$head" "$from" "$covered"
}

write_record() {
  base=$1
  from=$2
  reviewed=$(commit_of "$3")
  is_ancestor "$base" "$reviewed" || refuse "$base is not in the history of $reviewed"
  is_ancestor "$from" "$reviewed" || refuse "$from is not in the history of $reviewed"
  if [ "$(commit_of "$from")" != "$(commit_of "$base")" ]; then
    [ "$(record_field base || true)" = "$base" ] && [ "$(record_field commit || true)" = "$(commit_of "$from")" ] \
      || refuse "the record does not end at $from for $base, so $from..$reviewed alone is not the whole release; review from $base"
  fi
  printf 'base %s\ncommit %s\nwritten %s\n' "$base" "$reviewed" "$(date -u +%Y-%m-%dT%H:%M:%SZ)" >"$record.new"
  mv "$record.new" "$record"
  echo "recorded: $base..$reviewed is reviewed"
}

# Refuses unless v<version> can be made on <head>.
check_version() {
  version=$1
  head=$2
  echo "$version" | grep -Eq '^[0-9]+\.[0-9]+\.[0-9]+(-rc\.[0-9]+)?$' || refuse "'$version' is not X.Y.Z or X.Y.Z-rc.N"
  manifest_version=$(git show "$head:apps/native/core/Cargo.toml" | sed -n 's/^version = "\(.*\)"/\1/p' | head -1)
  [ "${version%%-rc.*}" = "$manifest_version" ] || refuse "core/Cargo.toml at HEAD is $manifest_version, not ${version%%-rc.*}"
  ! git rev-parse --verify --quiet "refs/tags/v$version" >/dev/null || refuse "v$version already exists"
}

make_unreviewed_tag() {
  head=$(commit_of HEAD)
  check_version "$1" "$head"
  git tag -a "v$version" -m "Northroom $version" -m "Unreviewed-commit: $head" "$head"
  echo "made v$version, not reviewed; push it with: git push origin v$version"
}

make_tag() {
  head=$(commit_of HEAD)
  check_version "$1" "$head"
  [ -f "$record" ] || refuse "nothing is reviewed yet: run /release-review"
  reviewed=$(record_field commit)
  if [ "$reviewed" != "$head" ]; then
    if is_ancestor "$reviewed" "$head"; then
      refuse "$(git rev-list --count "$reviewed..$head") commit(s) came after the review of $(short "$reviewed"): run /release-review again (it reads only those)"
    fi
    refuse "HEAD is not the reviewed commit $(short "$reviewed") or after it: run /release-review"
  fi
  base=$(record_field base)
  last=$(last_release_before "$head")
  is_ancestor "$base" "$last" || refuse "the review read from $base, after the last release $last"
  git tag -a "v$version" -m "Northroom $version" -m "Reviewed-from: $base
Reviewed-commit: $head" "$head"
  echo "made v$version on the reviewed commit; push it with: git push origin v$version"
}

verify_tag() {
  tag=$1
  [ "$(git cat-file -t "refs/tags/$tag" 2>/dev/null)" = tag ] \
    || refuse "$tag is not an annotated tag; a release tag is made by scripts/review-record.sh tag"
  tagged=$(commit_of "refs/tags/$tag")
  named=$(git cat-file tag "refs/tags/$tag" | sed -nE '/^(Reviewed|Unreviewed)-commit: /p' | head -1)
  [ -n "$named" ] || refuse "$tag names no commit; a release tag is made by scripts/review-record.sh tag"
  [ "${named#*: }" = "$tagged" ] || refuse "$tag is on $tagged, but names ${named#*: }"
  if [ $# -gt 1 ]; then
    [ "$2" = "$tagged" ] || refuse "this run is on $2, but $tag is on $tagged"
  fi
  case "$named" in
    Un*) echo "ok: $tag is released without a review, as the tag says" ;;
    *) echo "ok: $tag is the commit the release review read" ;;
  esac
}

case "${1:-}" in
  status) [ $# -le 2 ] || refuse "usage: review-record.sh status [<base tag>]"; show_status "${2:-}" ;;
  write) [ $# -eq 4 ] || refuse "usage: review-record.sh write <base tag> <from> <commit>"; write_record "$2" "$3" "$4" ;;
  tag) [ $# -eq 2 ] || refuse "usage: review-record.sh tag <version>"; make_tag "$2" ;;
  tag-unreviewed) [ $# -eq 2 ] || refuse "usage: review-record.sh tag-unreviewed <version>"; make_unreviewed_tag "$2" ;;
  verify) [ $# -ge 2 ] && [ $# -le 3 ] || refuse "usage: review-record.sh verify <tag> [<commit>]"; shift; verify_tag "$@" ;;
  *) refuse "usage: review-record.sh status|write|tag|tag-unreviewed|verify (see the top of this file)" ;;
esac
