from app import steps  # => import jobs/clean/app/steps.py


def main(run_step=None) -> None:
    if run_step:
        run_step("a parameter, not the function")
    steps.run_step("clean")  # => call jobs/clean/app/steps.py::run_step
