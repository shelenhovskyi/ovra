"""Lists tests that failed and then passed on a retry, for the CI step summary.

Usage: python3 scripts/flaky_summary.py <nextest junit.xml>
Prints nothing when the file is missing or no test needed a retry.
"""

import sys
import xml.etree.ElementTree as ET


def flaky(path):
    try:
        root = ET.parse(path).getroot()
    except (OSError, ET.ParseError):
        return []
    names = []
    for suite in root.iter("testsuite"):
        for case in suite.iter("testcase"):
            if case.find("flakyFailure") is not None and case.find("failure") is None:
                names.append(f"{suite.get('name', '')} {case.get('name', '')}".strip())
    return names


def main():
    names = flaky(sys.argv[1])
    if names:
        print("### Flaky (passed on retry)\n")
        print("\n".join(f"- `{n}`" for n in names))


if __name__ == "__main__":
    main()
