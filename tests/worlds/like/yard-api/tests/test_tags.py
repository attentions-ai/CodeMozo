from app.routes.tags import create_tag, list_tags


def test_there_are_no_tags():
    assert list_tags() == []


def test_a_tag_is_made():
    assert create_tag
