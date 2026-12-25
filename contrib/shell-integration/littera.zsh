# Littera shell integration for Zsh (~/.zshrc)
# Emits OSC 7 (working directory for new tabs) and OSC 133 (prompt marks for Ctrl+Shift+Up/Down).
#
# Install: add the following line to ~/.zshrc:
#   source /path/to/littera.zsh

if [[ "${TERM_PROGRAM:-}" == "littera" ]]; then
  autoload -Uz add-zsh-hook

  __littera_preexec() {
    printf '\033]133;C\007'
  }

  __littera_precmd() {
    local status=$?
    printf '\033]133;D;%d\007' "$status"
    printf '\033]7;file://localhost%s\007' "${PWD// /%20}"
    printf '\033]133;A\007'
  }

  add-zsh-hook precmd __littera_precmd
  add-zsh-hook preexec __littera_preexec
  PROMPT="${PROMPT}%{\033]133;B\007%}"
fi
