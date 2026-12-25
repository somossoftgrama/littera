# Littera shell integration for Bash (~/.bashrc)
# Emits OSC 7 (working directory for new tabs) and OSC 133 (prompt marks for Ctrl+Shift+Up/Down).
#
# Install: add the following line to ~/.bashrc:
#   source /path/to/littera.bash

if [[ "${TERM_PROGRAM:-}" == "littera" ]]; then
  __littera_in_cmd=0

  __littera_preexec() {
    if (( ! __littera_in_cmd )); then
      __littera_in_cmd=1
      printf '\033]133;C\007'
    fi
  }

  __littera_precmd() {
    local status=$?
    if (( __littera_in_cmd )); then
      printf '\033]133;D;%d\007' "$status"
      __littera_in_cmd=0
    fi
    # OSC 7: report current working directory (local host)
    printf '\033]7;file://localhost%s\007' "${PWD// /%20}"
    # OSC 133;A: prompt start
    printf '\033]133;A\007'
  }

  if [[ -z "${__littera_prompt_installed:-}" ]]; then
    __littera_prompt_installed=1
    trap '__littera_preexec' DEBUG
    if [[ -n "${PROMPT_COMMAND:-}" ]]; then
      PROMPT_COMMAND="__littera_precmd; ${PROMPT_COMMAND}"
    else
      PROMPT_COMMAND="__littera_precmd"
    fi
    PS1="${PS1}\[\033]133;B\007\]"
  fi
fi
