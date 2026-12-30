import type { KnownEvent } from "../dto/events";

/** The run of `runtimeEvents`. */
export const runtimeEventsRun = "run_01MB3TSQMVVR2VXH5S6MGR7DRN";
/**
 * What `events.subscribe` sent of one turn on OMP that reasoned, called tools, kept a todo list,
 * started a subagent, shortened the conversation and tried a model again. Two more calls are left
 * out.
 */
export const runtimeEvents = [
  {
    type: "task.started",
    data: {
      task_id: "run_01MB3TSQMVVR2VXH5S6MGR7DRN",
    },
  },
  {
    type: "agent.thinking_delta",
    data: {
      agent_id: "run_01MB3TSQMVVR2VXH5S6MGR7DRN",
      text: "First ",
    },
  },
  {
    type: "agent.thinking_delta",
    data: {
      agent_id: "run_01MB3TSQMVVR2VXH5S6MGR7DRN",
      text: "thought.",
    },
  },
  {
    type: "agent.thinking_delta",
    data: {
      agent_id: "run_01MB3TSQMVVR2VXH5S6MGR7DRN",
      text: "\n\nSecond.",
    },
  },
  {
    type: "agent.usage",
    data: {
      agent_id: "run_01MB3TSQMVVR2VXH5S6MGR7DRN",
      usage: {
        cache_read_tokens: 1000,
        cache_write_tokens: 0,
        context_tokens: 1120,
        context_window: 128000,
        cost_micro_usd: 12500,
        input_tokens: 100,
        output_tokens: 20,
      },
    },
  },
  {
    type: "tool.requested",
    data: {
      call_id: "call_303bcc68e4b65709339f5774d8e5679a",
      risk: "medium",
      stored_call_id: "call_303bcc68e4b65709339f5774d8e5679a",
      summary: "external runtime tool requested",
      tool_id: "bash",
    },
  },
  {
    type: "tool.started",
    data: {
      call_id: "call_303bcc68e4b65709339f5774d8e5679a",
      stored_call_id: "call_303bcc68e4b65709339f5774d8e5679a",
    },
  },
  {
    type: "tool.detail",
    data: {
      call_id: "call_303bcc68e4b65709339f5774d8e5679a",
      part: "arguments",
      stored_call_id: "call_303bcc68e4b65709339f5774d8e5679a",
      text: "{\"command\":\"make\"}",
      truncated: false,
    },
  },
  {
    type: "tool.detail",
    data: {
      call_id: "call_303bcc68e4b65709339f5774d8e5679a",
      part: "output",
      stored_call_id: "call_303bcc68e4b65709339f5774d8e5679a",
      text: "one\n",
      truncated: false,
    },
  },
  {
    type: "tool.detail",
    data: {
      call_id: "call_303bcc68e4b65709339f5774d8e5679a",
      part: "result",
      stored_call_id: "call_303bcc68e4b65709339f5774d8e5679a",
      text: "one\ntwo\n\nexit 0",
      truncated: false,
    },
  },
  {
    type: "tool.completed",
    data: {
      call_id: "call_303bcc68e4b65709339f5774d8e5679a",
      duration_ms: 21,
      stored_call_id: "call_303bcc68e4b65709339f5774d8e5679a",
      summary: "external runtime tool completed",
    },
  },
  {
    type: "tool.requested",
    data: {
      call_id: "call_b9c37676f83114c25ece2bf852313a26",
      risk: "medium",
      stored_call_id: "call_b9c37676f83114c25ece2bf852313a26",
      summary: "external runtime tool requested",
      tool_id: "read",
    },
  },
  {
    type: "tool.started",
    data: {
      call_id: "call_b9c37676f83114c25ece2bf852313a26",
      stored_call_id: "call_b9c37676f83114c25ece2bf852313a26",
    },
  },
  {
    type: "tool.detail",
    data: {
      call_id: "call_b9c37676f83114c25ece2bf852313a26",
      part: "arguments",
      stored_call_id: "call_b9c37676f83114c25ece2bf852313a26",
      text: "{\"path\":\"no.txt\"}",
      truncated: false,
    },
  },
  {
    type: "tool.detail",
    data: {
      call_id: "call_b9c37676f83114c25ece2bf852313a26",
      part: "result",
      stored_call_id: "call_b9c37676f83114c25ece2bf852313a26",
      text: "File not found",
      truncated: false,
    },
  },
  {
    type: "tool.failed",
    data: {
      call_id: "call_b9c37676f83114c25ece2bf852313a26",
      code: "external_tool_failed",
      message: "external runtime tool failed; details in encrypted run history",
      stored_call_id: "call_b9c37676f83114c25ece2bf852313a26",
    },
  },
  {
    type: "agent.todos",
    data: {
      agent_id: "run_01MB3TSQMVVR2VXH5S6MGR7DRN",
      phases: [
        {
          items: [
            {
              status: "completed",
              text: "Compile",
            },
            {
              status: "in_progress",
              text: "Test",
            },
            {
              status: "blocked",
              text: "Ship",
            },
          ],
          name: "Build",
        },
      ],
    },
  },
  {
    type: "agent.subagent",
    data: {
      agent_id: "run_01MB3TSQMVVR2VXH5S6MGR7DRN",
      current_tool: null,
      description: "Look around",
      name: "explore",
      status: "running",
      subagent_id: "subagent_d2e4ab3d96aa37d0a788eed7179b9b3a",
      tokens: null,
      tool_calls: null,
    },
  },
  {
    type: "agent.subagent",
    data: {
      agent_id: "run_01MB3TSQMVVR2VXH5S6MGR7DRN",
      current_tool: "grep",
      description: "Look around",
      name: "explore",
      status: "running",
      subagent_id: "subagent_d2e4ab3d96aa37d0a788eed7179b9b3a",
      tokens: 50,
      tool_calls: 1,
    },
  },
  {
    type: "agent.subagent",
    data: {
      agent_id: "run_01MB3TSQMVVR2VXH5S6MGR7DRN",
      current_tool: null,
      description: "Look around",
      name: "explore",
      status: "running",
      subagent_id: "subagent_d2e4ab3d96aa37d0a788eed7179b9b3a",
      tokens: 90,
      tool_calls: 2,
    },
  },
  {
    type: "agent.subagent",
    data: {
      agent_id: "run_01MB3TSQMVVR2VXH5S6MGR7DRN",
      current_tool: null,
      description: "Look around",
      name: "explore",
      status: "cancelled",
      subagent_id: "subagent_d2e4ab3d96aa37d0a788eed7179b9b3a",
      tokens: 90,
      tool_calls: 2,
    },
  },
  {
    type: "agent.notice",
    data: {
      agent_id: "run_01MB3TSQMVVR2VXH5S6MGR7DRN",
      level: "info",
      message: "OMP is shortening the conversation.",
      source: "compaction",
    },
  },
  {
    type: "agent.notice",
    data: {
      agent_id: "run_01MB3TSQMVVR2VXH5S6MGR7DRN",
      level: "info",
      message: "OMP shortened the conversation to make room for more.",
      source: "compaction",
    },
  },
  {
    type: "agent.notice",
    data: {
      agent_id: "run_01MB3TSQMVVR2VXH5S6MGR7DRN",
      level: "warning",
      message: "The model did not answer. OMP asks again in 2 s (attempt 1 of 3).",
      source: "retry",
    },
  },
  {
    type: "agent.notice",
    data: {
      agent_id: "run_01MB3TSQMVVR2VXH5S6MGR7DRN",
      level: "warning",
      message: "The model did not answer. OMP goes on with fixture-provider/small.",
      source: "retry",
    },
  },
  {
    type: "agent.notice",
    data: {
      agent_id: "run_01MB3TSQMVVR2VXH5S6MGR7DRN",
      level: "warning",
      message: "A setting is old",
      source: "config",
    },
  },
  {
    type: "agent.notice",
    data: {
      agent_id: "run_01MB3TSQMVVR2VXH5S6MGR7DRN",
      level: "info",
      message: "Saved",
      source: null,
    },
  },
  {
    type: "agent.usage",
    data: {
      agent_id: "run_01MB3TSQMVVR2VXH5S6MGR7DRN",
      usage: {
        cache_read_tokens: 2000,
        cache_write_tokens: 0,
        context_tokens: 1300,
        context_window: 128000,
        cost_micro_usd: 25000,
        input_tokens: 200,
        output_tokens: 40,
      },
    },
  },
  {
    type: "agent.run_delta",
    data: {
      agent_id: "run_01MB3TSQMVVR2VXH5S6MGR7DRN",
      text: "did rich",
    },
  },
  {
    type: "agent.delta",
    data: {
      text: "did rich",
    },
  },
  {
    type: "task.completed",
    data: {
      task_id: "run_01MB3TSQMVVR2VXH5S6MGR7DRN",
    },
  },
] satisfies KnownEvent[];
