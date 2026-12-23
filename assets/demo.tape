# Demo GIF for the README.
#
# Regenerate with `vhs assets/demo.tape` from the repository root, against a
# throwaway Profilarr that has linked its default database, with
# PROFILARR_BASE_URL and PROFILARR_API_KEY exported in the calling shell. The
# tape creates one backup.

Output assets/demo.gif

Require profilarr
Require jq

Set Shell "bash"
Set FontSize 16
Set Width 1280
Set Height 640
Set Padding 24
Set TypingSpeed 40ms
Set Theme "Catppuccin Mocha"

Hide
Type "export PS1='$ ' && clear"
Enter
Show

Type "profilarr status"
Sleep 500ms
Enter
Sleep 4s

Type "clear && profilarr databases list"
Sleep 500ms
Enter
Sleep 4s

Type "profilarr backups create --wait"
Sleep 500ms
Enter
Sleep 5s

Type "profilarr backups list"
Sleep 500ms
Enter
Sleep 4s

Type `profilarr -o json status | jq -r '.databases[] | [.name, .counts.customFormats] | @tsv'`
Sleep 500ms
Enter
Sleep 5s
