// A turn of the chat as it reads: the person's message on the right, one that never reached the
// app marked so; the assistant's under its mark, with what it asks to do, or a sign it is working
// on an answer.
import { AgentTurn, ChatMessage, Working as Underway } from "@aikuora/ui";
import type { ReactElement, ReactNode } from "react";

import type { Said } from "./conversation.ts";

export function PersonMessage({ said }: { said: Said }): ReactElement {
  return (
    <ChatMessage.Root unsent={said.unsent ?? false}>
      <ChatMessage.Text>{said.text}</ChatMessage.Text>
      <ChatMessage.Unsent />
    </ChatMessage.Root>
  );
}

export function AssistantTurn({ children }: { children: ReactNode }): ReactElement {
  return (
    <AgentTurn.Root>
      <AgentTurn.Mark />
      <AgentTurn.Content>
        <AgentTurn.Name>Assistant</AgentTurn.Name>
        {children}
      </AgentTurn.Content>
    </AgentTurn.Root>
  );
}

export function AssistantWords({ text }: { text: string }): ReactElement {
  return <AgentTurn.Text>{text}</AgentTurn.Text>;
}

export function Working(): ReactElement {
  return (
    <AssistantTurn>
      <Underway.Root />
    </AssistantTurn>
  );
}
