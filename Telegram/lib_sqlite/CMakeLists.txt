# This is the source code of LuxuryGram for Desktop.
# See LEGAL for license and copyright information.

# Bundled SQLite 3.53.4 built as a separate C target with FTS5 enabled.
# A separate target keeps the client's strict C++ warning-as-error options
# off the upstream amalgamation.

add_library(luxury_sqlite STATIC)
add_library(luxurygram::lib_sqlite ALIAS luxury_sqlite)

get_filename_component(sqlite_loc ../SourceFiles/luxury/libs/sqlite REALPATH)

target_sources(luxury_sqlite
PRIVATE
    ${sqlite_loc}/sqlite3.c
)

target_include_directories(luxury_sqlite
PUBLIC
    ${sqlite_loc}
)

set_target_properties(luxury_sqlite PROPERTIES
    C_STANDARD 11
    C_STANDARD_REQUIRED ON
    C_VISIBILITY_PRESET hidden
    COMPILE_WARNING_AS_ERROR OFF
)

target_compile_definitions(luxury_sqlite
PRIVATE
    SQLITE_ENABLE_FTS5
    SQLITE_DQS=0
    SQLITE_THREADSAFE=1
    SQLITE_DEFAULT_MEMSTATUS=0
    SQLITE_OMIT_DEPRECATED
    SQLITE_OMIT_LOAD_EXTENSION
    SQLITE_TEMP_STORE=2
    SQLITE_DEFAULT_WAL_SYNCHRONOUS=1
    SQLITE_LIKE_DOESNT_MATCH_BLOBS
)

if (MSVC)
    target_compile_options(luxury_sqlite PRIVATE
        /wd4018
        /wd4100
        /wd4127
        /wd4242
        /wd4244
        /wd4245
        /wd4267
        /wd4388
        /wd4389
        /wd4456
        /wd4457
        /wd4701
        /wd4706
        /wd4820
        /wd4996
        /wd5045
    )
else()
    target_compile_options(luxury_sqlite PRIVATE
        -Wno-sign-compare
        -Wno-unused-parameter
        -Wno-unused-but-set-variable
        -Wno-implicit-fallthrough
        -Wno-cast-function-type
    )
    if (NOT APPLE)
        find_package(Threads REQUIRED)
        target_link_libraries(luxury_sqlite PUBLIC Threads::Threads)
    endif()
endif()
