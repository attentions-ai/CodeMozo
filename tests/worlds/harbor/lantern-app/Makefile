# The tasks of the lantern. Each line of a task is a line of the shell, run in this folder.
PYTHON ?= python3
TOOLS := tools

.PHONY: tidy serve lost other

tidy:
# A name that the file gives a value is that value.
# => runs tools/trim.py
	@$(PYTHON) $(TOOLS)/trim.py --all

serve: tidy
# => runs app/main.py
	$(PYTHON) -m app.main
# The program is a script of the code. The words after it are for the script.
# => runs tools/start.sh
	-./tools/start.sh $(PYTHON) tools/trim.py
# A line that goes on after a backslash is one line.
# => runs tools/trim.py; runs app/flags.py
	$(PYTHON) tools/trim.py && \
		$(PYTHON) app/flags.py

lost:
# The folder tools is in the code, and this file is not in it.
# ??
	$(PYTHON) tools/lost.py

other:
# A name with no value in the file, a folder after cd, and a tool from outside say nothing.
	$(RUNNER) tools/trim.py
	cd tools && $(PYTHON) trim.py
	pip install -r requirements.txt
