# Checks of the formula functions

Written by `tests/function_checks.rs`.

**61 of 68 answered as the file says.**

- errorsAskedAbout#1: =ISERROR(ERROR("no")) -> Err("OpenDuct does not have ISERROR yet\n  ISERROR(ERROR(\"no\"))\n  ^")
- errorsAskedAbout#2: =ISERROR(LN(0)) -> Err("OpenDuct does not have ISERROR yet\n  ISERROR(LN(0))\n  ^")
- errorsAskedAbout#3: =ISERROR(1 / 2) -> Err("OpenDuct does not have ISERROR yet\n  ISERROR(1 / 2)\n  ^")
- errorsAskedAbout#4: =ISERROR(BLANK()) -> Err("OpenDuct does not have ISERROR yet\n  ISERROR(BLANK())\n  ^")
- errorsAskedAbout#5: =ISBLANKORERROR(BLANK()) -> Err("OpenDuct does not have ISBLANKORERROR yet\n  ISBLANKORERROR(BLANK())\n  ^")
- errorsAskedAbout#6: =ISBLANKORERROR(ERROR("no")) -> Err("OpenDuct does not have ISBLANKORERROR yet\n  ISBLANKORERROR(ERROR(\"no\"))\n  ^")
- errorsAskedAbout#7: =ISBLANKORERROR(7) -> Err("OpenDuct does not have ISBLANKORERROR yet\n  ISBLANKORERROR(7)\n  ^")
