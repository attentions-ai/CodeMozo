function Tally() {
  this.count = 0;
}

Tally.prototype.add = Tally.prototype.plus = function add() {
  this.count += 1;
  return this;
};

module.exports = Tally;
