# Sourced, with $root set to the repo, by capture.sh. `fixture_of <spec>` prints the fixture scenario a capture spec runs
# against, then the VAR=value words to start it with: a script's own `fixture` and `env` lines, or else fixtures.txt's
# line for the screen's name.
fixture_of() {
  case $1 in
    *.txt)
      scenario= env=
      while read -r word rest; do
        case $word in
          fixture) scenario=$rest ;;
          env)
            for w in $rest; do
              case $w in [A-Za-z_]*=*) ;; *) echo "$1: env takes VAR=value words, not $w" >&2; return 1 ;; esac
            done
            env="$env $rest" ;;
        esac
      done < "$1"
      [ -n "$scenario" ] || scenario=$(fixture_of "$(basename "$1" .txt)")
      echo "$scenario$env"
      return ;;
  esac
  while read -r glob scenario env; do
    case $glob in '' | '#'*) continue ;; esac
    # Unquoted on purpose: the glob is the pattern.
    case ${1%%=*} in $glob) echo "$scenario${env:+ $env}"; return ;; esac
  done < "$root/.ui-review/fixture/fixtures.txt"
}
