"""Build each unused setting beside its control."""
from release import cases, main


def examples():
    wanted = {"NoNamedLink", "Hello", "UnusedSetting", "UnusedHelloSetting"}
    apps = [case for case in cases("both") if case[0] in wanted]
    assert {case[0] for case in apps} == wanted and len(apps) == 4
    return apps


if __name__ == "__main__":
    main("both", examples())
