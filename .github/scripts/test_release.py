import unittest

from release import plan


class Plan(unittest.TestCase):
    def check(self, tags, head, channel, expected, bump="patch"):
        result = plan(tags, head, channel, bump)
        self.assertEqual((result["tag"], result["previous"], result["skip"]), expected)

    def test_versions(self):
        self.check([], [], "stable", ("0.0.1", "", "false"))
        self.check(["0.0.9", "0.0.10"], [], "stable", ("0.0.11", "0.0.10", "false"))
        self.check(["0.0.1"], [], "nightly", ("0.0.2-nightly.1", "0.0.1", "false"))
        nightlies = ["0.0.1", "0.0.2-nightly.9", "0.0.2-nightly.10"]
        self.check(nightlies, [], "nightly", ("0.0.2-nightly.11", "0.0.2-nightly.10", "false"))
        self.check(nightlies, [], "stable", ("0.0.2", "0.0.1", "false"))
        # A test build of 0.1.0 is out, so the next release is not a lower one.
        self.check(["0.0.1", "0.1.0-nightly.1"], [], "stable", ("0.1.0", "0.0.1", "false"))
        self.check(["0.0.1"], [], "stable", ("1.0.0", "0.0.1", "false"), bump="major")

    def test_a_released_commit_is_skipped_unless_a_bump_is_chosen(self):
        self.check(["0.0.1"], ["0.0.1"], "stable", ("0.0.2", "0.0.1", "true"))
        self.check(["0.0.1"], ["0.0.1"], "nightly", ("0.0.2-nightly.1", "0.0.1", "true"))
        self.check(["0.0.1"], ["0.0.1"], "stable", ("0.1.0", "0.0.1", "false"), bump="minor")
        tested = ["0.0.1", "0.0.2-nightly.1"]
        self.check(tested, ["0.0.2-nightly.1"], "stable", ("0.0.2", "0.0.1", "false"))


if __name__ == "__main__":
    unittest.main()
