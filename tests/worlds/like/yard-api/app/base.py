class Dated:
    made_on = None

    def age(self, today):
        return today - self.made_on
