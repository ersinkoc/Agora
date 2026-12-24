# Read the English usage block first. Check command names and flags in guide examples
# without running anything. This does not try to validate paths, values or required arguments.
NR == FNR {
    if ($0 == "cli-usage =") usage = 1
    else if (/^[^[:space:]]/) usage = 0
    if (usage && $1 == "agora") {
        name = $2 ~ /^\[/ ? "" : $2
        key = name ~ /^(hub|wing|agent|task|project|mesh|terminal)$/ ? name " " $3 : name
        help[name] = help[name] " " $0
        if (key != name) help[key] = help[key] " " $0
    }
    next
}
# The commands topic quotes the usage grammar itself; its Rust test checks each row against cli-usage.
FILENAME ~ /^docs\/manual\/(tr\/)?commands\.md$/ { next }
function error_at(example, word) {
    print FILENAME ":" FNR ": unknown command word or option " word " in " example
    bad = 1
}
function check(example,    words,n,i,cmd,word,line,depth) {
    sub(/^[[:space:]]*(sudo[[:space:]]+)?(target\/release\/|\.\/)?agora[[:space:]]*/, "", example)
    sub(/[[:space:]]+#.*/, "", example)
    n = split(example, words, /[[:space:]]+/)
    # ADR-0188: `agora node` is the earlier name of `agora wing` and always works; the usage page lists the latter.
    if (words[1] == "node") words[1] = "wing"
    cmd = words[1] ~ /^[-[]/ ? "" : words[1]
    if (!(cmd in help)) { error_at(example, cmd); return }
    if (cmd ~ /^(hub|wing|agent|task|project|mesh|terminal)$/ && n >= 2 && words[2] !~ /^-/) {
        if (!((cmd " " words[2]) in help)) { error_at(example, words[2]); return }
        line = help[cmd " " words[2]]
    } else line = help[cmd]
    gsub(/[^a-z0-9_-]+/, " ", line)
    # The first word after these commands names an operation. Join addresses,
    # manual topics and other positional arguments are not command names.
    depth = cmd ~ /^(adapter|agent|confinement|hub|mesh|wing|pair|password|plugin|project|quota|remote|service|task|team|terminal|workspaces)$/ ? 2 : 1
    if ((cmd == "hub" && words[2] ~ /^(audit|fleet|metrics-token|plugin|plugins|prices|releases|remote-helpers|ssh|standby|task-review|themes|token|user)$/) ||
        (cmd == "wing" && words[2] ~ /^(account|flow|github|secret|typing)$/) ||
        (cmd == "agent" && words[2] == "source") || (cmd == "quota" && words[2] == "group")) depth = 3
    for (i = 1; i <= n; i++) {
        word = words[i]
        # Optional arguments keep their brackets in usage tables; check the flag inside.
        gsub(/^\[+|\]+$/, "", word)
        if (word == "--help" || (word == "--version" && i == 1)) continue
        if (word !~ /^--/ && (i == 1 || i > depth || word !~ /^[a-z][a-z0-9_-]*$/)) continue
        sub(/=.*/, "", word)
        if (!index(" " line " ", " " word " ")) error_at(example, word)
    }
}
FNR == 1 { fence = 0; pending = "" }
/^[[:space:]]*```/ { fence = !fence; next }
fence {
    if (/^[[:space:]]*(sudo[[:space:]]+)?(target\/release\/|\.\/)?agora([[:space:]]|$)/) check($0)
    else if (/\|[[:space:]]+agora /) { sub(/^.*\|[[:space:]]+agora /, "agora "); check($0) }
    next
}
{
    # Markdown inline code can wrap between the command and its operation.
    if (pending != "") {
        $0 = "`" pending " " $0
        pending = ""
    }
    count = split($0, parts, "`")
    for (j = 2; j <= count; j += 2) {
        if (parts[j] !~ /^(sudo[[:space:]]+)?(target\/release\/|\.\/)?agora([[:space:]]|$)/) continue
        if (j == count) pending = parts[j]
        else check(parts[j])
    }
}
END { exit bad }
