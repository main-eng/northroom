# Locates Windows build tools for the Windows scripts (sourced in Git Bash): the Inno Setup
# compiler, and dumpbin and CMake from the newest Visual Studio C++ tools. Each function prints
# the tool's path or reports that it is missing.

iscc_path() {
  for candidate in "$(command -v iscc 2>/dev/null)" "/c/Program Files (x86)/Inno Setup 6/ISCC.exe" \
    "${LOCALAPPDATA:-}/Programs/Inno Setup 6/ISCC.exe"; do
    [ -n "$candidate" ] && [ -f "$candidate" ] && { echo "$candidate"; return 0; }
  done
  echo "no ISCC.exe: install Inno Setup 6 (winget install JRSoftware.InnoSetup)" >&2
  return 1
}

# The newest of <where> in Visual Studio's C++ tools.
of_visual_studio() {
  vswhere="/c/Program Files (x86)/Microsoft Visual Studio/Installer/vswhere.exe"
  [ -f "$vswhere" ] || { echo "no vswhere.exe: install Visual Studio's C++ build tools" >&2; return 1; }
  found=$("$vswhere" -latest -products '*' -find "$1" | tr -d '\r' | tail -1)
  [ -n "$found" ] || { echo "no ${1##*/} in Visual Studio's C++ tools" >&2; return 1; }
  cygpath -u "$found"
}

dumpbin_path() { of_visual_studio 'VC/Tools/MSVC/**/bin/Hostx64/x64/dumpbin.exe'; }
cmake_path() { of_visual_studio 'Common7/IDE/CommonExtensions/Microsoft/CMake/CMake/bin/cmake.exe'; }

# Runs a Windows program with its arguments untouched. Otherwise Git Bash rewrites arguments that
# start with / as paths (`/DIR=…`). Pass Windows-style paths.
windows_run() {
  MSYS2_ARG_CONV_EXCL='*' "$@"
}

# Ends the program this shell started as <pid>, and nothing else. Git Bash's `kill` also ends every
# process whose parent had the program's number. Windows gives the number of a process that has gone
# to another, so that can be one of the system's own (winlogon's: the job could not go on).
windows_end() {
  number=$(cat "/proc/$1/winpid" 2>/dev/null) || return 0
  windows_run taskkill /F /PID "$number" >/dev/null 2>&1 || true
}
