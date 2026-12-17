from app.steps import run_step  # => import jobs/clean/app/steps.py::run_step


def test_run_step():
    assert run_step("x") == 0  # => call jobs/clean/app/steps.py::run_step
