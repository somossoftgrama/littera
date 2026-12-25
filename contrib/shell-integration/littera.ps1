# Littera shell integration for PowerShell ($PROFILE)
# Emits OSC 7 (working directory for new tabs) and OSC 133 (prompt marks for Ctrl+Shift+Up/Down).
#
# Install: add the following line to your PowerShell $PROFILE:
#   . "C:\path\to\littera.ps1"

if ($env:TERM_PROGRAM -eq "littera") {
    $__littera_orig_prompt = $function:prompt

    function global:prompt {
        $lastSuccess = $?
        $exitCode = if ($lastSuccess) { 0 } elseif ($null -ne $global:LASTEXITCODE) { $global:LASTEXITCODE } else { 1 }
        $esc = [char]27
        $bel = [char]7

        # OSC 133;D — previous command finished
        $out = "${esc}]133;D;${exitCode}${bel}"

        # OSC 7 — current working directory (file://localhost/...)
        $loc = $executionContext.SessionState.Path.CurrentLocation
        if ($loc.Provider.Name -eq "FileSystem") {
            $path = $loc.ProviderPath -replace '\\', '/'
            $encoded = [System.Uri]::EscapeUriString($path)
            $out += "${esc}]7;file://localhost/${encoded}${bel}"
        }

        # OSC 133;A — prompt start, original prompt, OSC 133;B — prompt end
        $out += "${esc}]133;A${bel}"
        if ($null -ne $__littera_orig_prompt) {
            $out += (& $__littera_orig_prompt)
        } else {
            $out += "PS $($loc.Path)> "
        }
        $out += "${esc}]133;B${bel}"
        return $out
    }
}
