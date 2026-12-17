from app.steps import run_step  # => import jobs/count/app/steps.py::run_step


def main() -> None:
    run_step("count")  # => call jobs/count/app/steps.py::run_step


if __name__ == "__main__":
    main()  # => call ::main
