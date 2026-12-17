def run_step(name: str) -> int:
    def inner() -> int:
        return 0

    return inner()  # => call ::run_step.inner
