//! Shell completion script generator built directly from `clap::Command` reflection.

use std::io::{self, Write};

use clap::{Command, ValueEnum};

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum Shell {
    Bash,
    Zsh,
    Fish,
    Powershell,
}

fn subcommand_names(cmd: &Command) -> Vec<&str> {
    cmd.get_subcommands()
        .filter(|sub| !sub.is_hide_set())
        .map(Command::get_name)
        .collect()
}

fn long_flags(cmd: &Command) -> Vec<String> {
    cmd.get_arguments()
        .filter_map(|arg| arg.get_long().map(|long| format!("--{long}")))
        .collect()
}

pub fn generate(shell: Shell, cmd: &Command, mut out: impl Write) -> io::Result<()> {
    let bin = cmd.get_name();
    match shell {
        Shell::Bash => write_bash(bin, cmd, &mut out),
        Shell::Zsh => write_zsh(bin, cmd, &mut out),
        Shell::Fish => write_fish(bin, cmd, &mut out),
        Shell::Powershell => write_powershell(bin, cmd, &mut out),
    }
}

fn write_bash(bin: &str, cmd: &Command, out: &mut impl Write) -> io::Result<()> {
    let top_subs = subcommand_names(cmd).join(" ");
    let global_flags = long_flags(cmd).join(" ");
    writeln!(
        out,
        r#"_{bin}_completions() {{
    local cur prev words cword
    COMPREPLY=()
    cur="${{COMP_WORDS[COMP_CWORD]}}"
    prev="${{COMP_WORDS[COMP_CWORD-1]}}"

    if [[ $COMP_CWORD -eq 1 ]]; then
        COMPREPLY=( $(compgen -W "{top_subs} {global_flags}" -- "$cur") )
        return 0
    fi

    local subcmd="${{COMP_WORDS[1]}}"
    case "$subcmd" in"#
    )?;
    for sub in cmd.get_subcommands().filter(|s| !s.is_hide_set()) {
        let name = sub.get_name();
        let nested = subcommand_names(sub);
        let flags = long_flags(sub);
        let words: Vec<String> = nested
            .into_iter()
            .map(str::to_string)
            .chain(flags)
            .collect();
        writeln!(
            out,
            "        {name})\n            COMPREPLY=( $(compgen -W \"{}\" -- \"$cur\") )\n            return 0\n            ;;",
            words.join(" ")
        )?;
    }
    writeln!(
        out,
        r#"    esac
}}
complete -F _{bin}_completions -o bashdefault -o default {bin}"#
    )
}

fn write_zsh(bin: &str, cmd: &Command, out: &mut impl Write) -> io::Result<()> {
    writeln!(out, "#compdef {bin}\n")?;
    writeln!(out, "_{bin}() {{")?;
    writeln!(out, "    local context state state_descr line")?;
    writeln!(out, "    typeset -A opt_args")?;
    writeln!(out, "    local -a commands")?;
    writeln!(out, "    commands=(")?;
    for sub in cmd.get_subcommands().filter(|s| !s.is_hide_set()) {
        let about = sub
            .get_about()
            .map(|a| a.to_string().replace('\'', "'\\''"))
            .unwrap_or_default();
        writeln!(out, "        '{}:{}'", sub.get_name(), about)?;
    }
    writeln!(out, "    )")?;
    writeln!(out, "    _arguments -C \\")?;
    for arg in cmd.get_arguments() {
        if let Some(long) = arg.get_long() {
            let help = arg
                .get_help()
                .map(|h| h.to_string().replace('\'', "'\\''"))
                .unwrap_or_default();
            if arg.get_action().takes_values() {
                writeln!(out, "        '--{long}[{help}]:value:' \\")?;
            } else {
                writeln!(out, "        '--{long}[{help}]' \\")?;
            }
        }
    }
    writeln!(out, "        '1:command:->cmd' \\")?;
    writeln!(out, "        '*::arg:->args'")?;
    writeln!(out, "    case $state in")?;
    writeln!(out, "        cmd)")?;
    writeln!(out, "            _describe 'command' commands")?;
    writeln!(out, "            ;;")?;
    writeln!(out, "        args)")?;
    writeln!(out, "            case $line[1] in")?;
    for sub in cmd.get_subcommands().filter(|s| !s.is_hide_set()) {
        let nested: Vec<String> = sub
            .get_subcommands()
            .filter(|s| !s.is_hide_set())
            .map(|s| {
                let about = s
                    .get_about()
                    .map(|a| a.to_string().replace('\'', "'\\''"))
                    .unwrap_or_default();
                format!("'{}:{}'", s.get_name(), about)
            })
            .collect();
        if !nested.is_empty() {
            writeln!(out, "                {})", sub.get_name())?;
            writeln!(out, "                    local -a subcommands")?;
            writeln!(
                out,
                "                    subcommands=({})",
                nested.join(" ")
            )?;
            writeln!(
                out,
                "                    _describe 'subcommand' subcommands"
            )?;
            writeln!(out, "                    ;;")?;
        }
    }
    writeln!(out, "            esac")?;
    writeln!(out, "            ;;")?;
    writeln!(out, "    esac")?;
    writeln!(out, "}}")?;
    writeln!(
        out,
        "if [[ \"$funcstack[1]\" = \"_{bin}\" ]]; then _{bin} \"$@\"; else compdef _{bin} {bin}; fi"
    )
}

fn write_fish(bin: &str, cmd: &Command, out: &mut impl Write) -> io::Result<()> {
    for arg in cmd.get_arguments() {
        if let Some(long) = arg.get_long() {
            let help = arg
                .get_help()
                .map(|h| h.to_string().replace('\'', "\\'"))
                .unwrap_or_default();
            writeln!(out, "complete -c {bin} -l {long} -d '{help}'")?;
        }
    }
    for sub in cmd.get_subcommands().filter(|s| !s.is_hide_set()) {
        let name = sub.get_name();
        let about = sub
            .get_about()
            .map(|a| a.to_string().replace('\'', "\\'"))
            .unwrap_or_default();
        writeln!(
            out,
            "complete -c {bin} -n '__fish_use_subcommand' -a '{name}' -d '{about}'"
        )?;
        for arg in sub.get_arguments() {
            if let Some(long) = arg.get_long() {
                let help = arg
                    .get_help()
                    .map(|h| h.to_string().replace('\'', "\\'"))
                    .unwrap_or_default();
                writeln!(
                    out,
                    "complete -c {bin} -n '__fish_seen_subcommand_from {name}' -l {long} -d '{help}'"
                )?;
            }
        }
        for nested in sub.get_subcommands().filter(|s| !s.is_hide_set()) {
            let nested_name = nested.get_name();
            let nested_about = nested
                .get_about()
                .map(|a| a.to_string().replace('\'', "\\'"))
                .unwrap_or_default();
            writeln!(
                out,
                "complete -c {bin} -n '__fish_seen_subcommand_from {name}' -a '{nested_name}' -d '{nested_about}'"
            )?;
        }
    }
    Ok(())
}

fn write_powershell(bin: &str, cmd: &Command, out: &mut impl Write) -> io::Result<()> {
    let top_subs: Vec<String> = subcommand_names(cmd)
        .into_iter()
        .map(|s| format!("'{s}'"))
        .collect();
    writeln!(
        out,
        r#"Register-ArgumentCompleter -Native -CommandName '{bin}' -ScriptBlock {{
    param($wordToComplete, $commandAst, $cursorPosition)
    $tokens = $commandAst.CommandElements | ForEach-Object {{ $_.ToString() }}
    $topCommands = @({subs})
    if ($tokens.Count -le 1 -or ($tokens.Count -eq 2 -and $wordToComplete -ne '')) {{
        $topCommands | Where-Object {{ $_ -like "$wordToComplete*" }} | ForEach-Object {{
            [System.Management.Automation.CompletionResult]::new($_, $_, 'ParameterValue', $_)
        }}
        return
    }}
    $sub = $tokens[1]
    $candidates = switch ($sub) {{"#,
        subs = top_subs.join(", ")
    )?;
    for sub in cmd.get_subcommands().filter(|s| !s.is_hide_set()) {
        let mut items: Vec<String> = subcommand_names(sub)
            .into_iter()
            .map(|s| format!("'{s}'"))
            .collect();
        items.extend(long_flags(sub).into_iter().map(|f| format!("'{f}'")));
        writeln!(
            out,
            "        '{}' {{ @({}) }}",
            sub.get_name(),
            items.join(", ")
        )?;
    }
    writeln!(
        out,
        r#"        default {{ @() }}
    }}
    $candidates | Where-Object {{ $_ -like "$wordToComplete*" }} | ForEach-Object {{
        [System.Management.Automation.CompletionResult]::new($_, $_, 'ParameterValue', $_)
    }}
}}"#
    )
}
