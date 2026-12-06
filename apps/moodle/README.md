# Moodle

Courses in a [Moodle](https://moodle.org) site - their sections, activities and pages - read through Moodle's web
services (its REST protocol, answering JSON).

## Source

Written by hand from Moodle's web service functions as Moodle itself defines them (MOODLE_405_STABLE:
`course/externallib.php`, `course/classes/external/helper_for_get_mods_by_courses.php`,
`mod/page/classes/external.php`, `webservice/rest/locallib.php`) and its developer page *Creating a web service
client* (<https://docs.moodle.org/dev/Creating_a_web_service_client>), read on 2026-12-04. Labels and descriptions are
our own words.

## Signing in

- **Your Moodle site's address and a web service token** (`moodle`). A site administrator turns on web services and
  the REST protocol (Site administration → Server → Web services), makes an external service with the functions
  `core_course_get_courses_by_field`, `core_course_get_contents` and `mod_page_get_pages_by_courses`, and a token for
  a user who can see the courses (enrolled in them, or a manager). The token goes on each request as `wstoken`, with
  `moodlewsrestformat=json`.
- Moodle answers a refusal - a wrong token, a course the user cannot see - with status 200 and the exception it met;
  it fails the step all the same, with Moodle's message and error code.

## Actions

- **Look up a course** (`get_course`): its full and short names, summary and category.
- **List a course's sections and activities** (`get_course_contents`): each section's name and summary, with its
  activities - names, kinds (page, quiz, forum...), descriptions and addresses.
- **List a course's pages** (`list_pages`): the Page activities with their whole text (HTML), the section each is in
  and when each was last changed.

## Not done

Files (downloading them needs the token in each file's address), books, quizzes and grades, users and enrolments,
and writing to a course.

## Tested

Not run against a live account; tested against recorded exchanges.

Tested with recorded exchanges only (added 2026-12-04): each action and two refusals, with made-up data.
